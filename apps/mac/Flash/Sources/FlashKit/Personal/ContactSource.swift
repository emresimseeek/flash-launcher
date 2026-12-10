import Contacts
import FlashCore
import Foundation

/// Raw value item decoded from Contacts.framework or a test fixture JSON file.
public struct RawContactValue: Decodable, Equatable, Sendable {
    public let value: String
    public let label: String

    public init(value: String, label: String = "") {
        self.value = value
        self.label = label
    }
}

/// Raw person record before name fallback, UTF-8 capping, and token assignment.
public struct RawContact: Decodable, Equatable, Sendable {
    public let fullName: String
    public let organization: String
    public let nickname: String
    public let emails: [RawContactValue]
    public let phones: [RawContactValue]

    public init(
        fullName: String = "",
        organization: String = "",
        nickname: String = "",
        emails: [RawContactValue] = [],
        phones: [RawContactValue] = []
    ) {
        self.fullName = fullName
        self.organization = organization
        self.nickname = nickname
        self.emails = emails
        self.phones = phones
    }
}

/// Result of one background contacts read.
public enum ContactReadOutcome: Equatable, Sendable {
    case loaded(records: [ContactRecord], peopleCount: Int, truncated: Bool)
    case failed(errorCode: Int)
}

/// Seam around `CNContactStore` so tests use an in-memory fake and timing mode uses fixtures.
@MainActor
public protocol ContactSource: AnyObject {
    var sourceTag: String { get }
    func authorizationStatus() -> PersonalAccess
    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void)
    func readContacts(done: @escaping @MainActor (ContactReadOutcome) -> Void)
    func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject?
    func removeChangeObserver(_ token: AnyObject)
}

/// Pure formatting and UTF-8 capping shared by OS reads and fixtures.
public enum ContactFormatterHelper {
    /// Truncates `text` at a Swift `Character` boundary so its UTF-8 byte count never exceeds `maxBytes`.
    public static func truncateUTF8(_ text: String, maxBytes: Int) -> String {
        guard maxBytes > 0 else { return "" }
        guard text.utf8.count > maxBytes else { return text }
        var index = text.startIndex
        var bytes = 0
        while index < text.endIndex {
            let next = text.index(after: index)
            let width = text[index].utf8.count
            if bytes + width > maxBytes {
                break
            }
            bytes += width
            index = next
        }
        return String(text[..<index])
    }

    /// Expands raw people into per-value `ContactRecord` entries in card order (emails before phones).
    public static func buildRecords(
        from contacts: [RawContact],
        maxValues: Int = CoreLimits.contactMaxValues,
        maxTextBytes: Int = CoreLimits.contactMaxTextBytes
    ) -> (records: [ContactRecord], peopleCount: Int, truncated: Bool) {
        var records: [ContactRecord] = []
        var peopleCount = 0
        var truncated = false

        for contact in contacts {
            let emails = contact.emails.compactMap { item -> RawContactValue? in
                let trimmed = item.value.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { return nil }
                return RawContactValue(value: item.value, label: item.label)
            }
            let phones = contact.phones.compactMap { item -> RawContactValue? in
                let trimmed = item.value.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { return nil }
                return RawContactValue(value: item.value, label: item.label)
            }
            if emails.isEmpty && phones.isEmpty {
                continue
            }

            let rawFullName = contact.fullName.trimmingCharacters(in: .whitespacesAndNewlines)
            let rawOrganization = contact.organization.trimmingCharacters(in: .whitespacesAndNewlines)
            let fallbackValue = emails.first?.value ?? phones.first?.value ?? ""
            let displayName =
                !rawFullName.isEmpty
                ? rawFullName
                : (!rawOrganization.isEmpty ? rawOrganization : fallbackValue)
            let cappedName = truncateUTF8(displayName, maxBytes: maxTextBytes)
            let cappedOrg = truncateUTF8(contact.organization, maxBytes: maxTextBytes)
            let cappedNick = truncateUTF8(contact.nickname, maxBytes: maxTextBytes)
            guard !cappedName.isEmpty else { continue }

            let personID = peopleCount
            peopleCount += 1
            var valueIndex = 0

            for (item, kind) in emails.map({ ($0, ContactValueKind.email) })
                + phones.map({ ($0, ContactValueKind.phone) })
            {
                if records.count >= maxValues {
                    truncated = true
                    return (records, peopleCount, truncated)
                }
                let cappedVal = truncateUTF8(item.value, maxBytes: maxTextBytes)
                guard !cappedVal.isEmpty else { continue }
                let token = "\(personID).\(valueIndex)"
                valueIndex += 1
                guard token.utf8.count <= CoreLimits.contactMaxTokenBytes else {
                    truncated = true
                    return (records, peopleCount, truncated)
                }
                let cappedLabel = truncateUTF8(item.label, maxBytes: maxTextBytes)
                records.append(
                    ContactRecord(
                        token: token,
                        name: cappedName,
                        organization: cappedOrg,
                        nickname: cappedNick,
                        value: cappedVal,
                        label: cappedLabel,
                        valueKind: kind
                    )
                )
            }
        }
        return (records, peopleCount, truncated)
    }
}

/// Live `CNContactStore` reader; creates and drops `CNContactStore` per background operation.
@MainActor
public final class MacContactSource: ContactSource {
    public let sourceTag = "os"
    private let queue = DispatchQueue(label: "flash.personal.contacts", qos: .utility)
    private let notificationCenter: NotificationCenter

    public init(notificationCenter: NotificationCenter = .default) {
        self.notificationCenter = notificationCenter
    }

    public func authorizationStatus() -> PersonalAccess {
        Self.mapAuthorizationStatus(CNContactStore.authorizationStatus(for: .contacts))
    }

    public func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
        queue.async {
            let store = CNContactStore()
            store.requestAccess(for: .contacts) { _, _ in
                Task { @MainActor in
                    done(Self.mapAuthorizationStatus(CNContactStore.authorizationStatus(for: .contacts)))
                }
            }
        }
    }

    public func readContacts(done: @escaping @MainActor (ContactReadOutcome) -> Void) {
        queue.async {
            let outcome = Self.readContactsSync()
            Task { @MainActor in
                done(outcome)
            }
        }
    }

    public func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? {
        notificationCenter.addObserver(
            forName: .CNContactStoreDidChange, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { handler() }
        }
    }

    public func removeChangeObserver(_ token: AnyObject) {
        notificationCenter.removeObserver(token)
    }

    private nonisolated static func mapAuthorizationStatus(_ status: CNAuthorizationStatus) -> PersonalAccess {
        switch status {
        case .authorized: return .authorized
        case .notDetermined: return .notDetermined
        case .denied: return .denied
        case .restricted: return .restricted
        @unknown default: return .couldNotCheck
        }
    }

    private nonisolated static func readContactsSync() -> ContactReadOutcome {
        let store = CNContactStore()
        let keys: [CNKeyDescriptor] = [
            CNContactFormatter.descriptorForRequiredKeys(for: .fullName),
            CNContactOrganizationNameKey as CNKeyDescriptor,
            CNContactNicknameKey as CNKeyDescriptor,
            CNContactEmailAddressesKey as CNKeyDescriptor,
            CNContactPhoneNumbersKey as CNKeyDescriptor,
        ]
        let request = CNContactFetchRequest(keysToFetch: keys)
        request.sortOrder = .userDefault
        var collected: [RawContact] = []
        var totalEstimatedValues = 0
        do {
            try store.enumerateContacts(with: request) { contact, stop in
                let formatted = CNContactFormatter.string(from: contact, style: .fullName) ?? ""
                let emails = contact.emailAddresses.map { item in
                    let label =
                        item.label.flatMap { $0.isEmpty ? nil : CNLabeledValue<NSString>.localizedString(forLabel: $0) }
                        ?? ""
                    return RawContactValue(value: item.value as String, label: label)
                }
                let phones = contact.phoneNumbers.map { item in
                    let label =
                        item.label.flatMap { $0.isEmpty ? nil : CNLabeledValue<NSString>.localizedString(forLabel: $0) }
                        ?? ""
                    return RawContactValue(value: item.value.stringValue, label: label)
                }
                collected.append(
                    RawContact(
                        fullName: formatted,
                        organization: contact.organizationName,
                        nickname: contact.nickname,
                        emails: emails,
                        phones: phones
                    )
                )
                totalEstimatedValues += emails.count + phones.count
                if totalEstimatedValues > CoreLimits.contactMaxValues {
                    stop.pointee = true
                }
            }
        } catch {
            return .failed(errorCode: (error as NSError).code)
        }
        let built = ContactFormatterHelper.buildRecords(from: collected)
        return .loaded(records: built.records, peopleCount: built.peopleCount, truncated: built.truncated)
    }
}

/// Timing-mode contact source reading `--personal-fixture` and answering `--personal-access-override`.
@MainActor
public final class FixtureContactSource: ContactSource {
    public let sourceTag = "fixture"
    private let fixtureDirectory: URL?
    private let accessOverride: PersonalAccessOverride?
    private var requestedInMemory: PersonalAccess?
    private let queue = DispatchQueue(label: "flash.personal.contacts.fixture", qos: .utility)

    public init(fixtureDirectory: URL?, accessOverride: PersonalAccessOverride?) {
        self.fixtureDirectory = fixtureDirectory
        self.accessOverride = accessOverride
    }

    public func authorizationStatus() -> PersonalAccess {
        if let requestedInMemory {
            return requestedInMemory
        }
        switch accessOverride {
        case .allowed, .none: return .authorized
        case .notAsked: return .notDetermined
        case .denied: return .denied
        }
    }

    public func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
        let next: PersonalAccess =
            switch authorizationStatus() {
            case .notDetermined: .authorized
            case let current: current
            }
        requestedInMemory = next
        Task { @MainActor in done(next) }
    }

    public func readContacts(done: @escaping @MainActor (ContactReadOutcome) -> Void) {
        let directory = fixtureDirectory
        queue.async {
            let outcome = Self.loadFixtureSync(directory: directory)
            Task { @MainActor in done(outcome) }
        }
    }

    public func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? { nil }
    public func removeChangeObserver(_ token: AnyObject) {}

    private nonisolated static func loadFixtureSync(directory: URL?) -> ContactReadOutcome {
        guard let directory else {
            return .loaded(records: [], peopleCount: 0, truncated: false)
        }
        let fileURL = directory.appending(path: "contacts.json", directoryHint: .notDirectory)
        guard FileManager.default.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            return .loaded(records: [], peopleCount: 0, truncated: false)
        }
        do {
            let data = try Data(contentsOf: fileURL)
            let decoded = try JSONDecoder().decode([RawContact].self, from: data)
            let built = ContactFormatterHelper.buildRecords(from: decoded)
            return .loaded(records: built.records, peopleCount: built.peopleCount, truncated: built.truncated)
        } catch {
            return .failed(errorCode: (error as NSError).code)
        }
    }
}
