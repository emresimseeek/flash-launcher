import FlashCore
import Foundation

/// The phase of a Flash Focus session as the core spells it.
public enum FocusSessionStatus: String, Codable, Sendable, Equatable {
    case idle, active, paused, snoozed

    /// A session exists (running, paused or snoozed).
    public var isRunning: Bool { self != .idle }
}

/// Block listed apps, or allow only listed apps.
public enum FocusBlockMode: String, Codable, Sendable, Equatable, CaseIterable {
    case block, allow

    public var title: String {
        switch self {
        case .block: "Block"
        case .allow: "Allow Only"
        }
    }
}

/// How long a snooze may last; `none` is the strict mode that refuses snoozing.
public enum FocusSnoozePolicy: String, Codable, Sendable, Equatable, CaseIterable {
    case none
    case oneMinute = "1m"
    case threeMinutes = "3m"
    case fiveMinutes = "5m"
    case tenMinutes = "10m"

    /// The longest snooze in minutes; zero when snoozing is off.
    public var minutes: Int {
        switch self {
        case .none: 0
        case .oneMinute: 1
        case .threeMinutes: 3
        case .fiveMinutes: 5
        case .tenMinutes: 10
        }
    }

    public var title: String {
        self == .none ? "Strict (No Snooze)" : "\(minutes) min"
    }

    /// The snooze lengths the menu offers: every step up to the policy's cap, because the core
    /// clamps a longer request down to it anyway.
    public var offeredMinutes: [Int] {
        [1, 3, 5, 10].filter { $0 <= minutes }
    }
}

/// An app Focus closed, kept so it can be opened again when the session ends. The core writes this
/// one in snake_case, unlike the state around it.
public struct FocusRestoreApp: Codable, Sendable, Equatable {
    public var appID: String
    public var launchPath: String
    public var name: String

    public init(appID: String, launchPath: String = "", name: String = "") {
        self.appID = appID
        self.launchPath = launchPath
        self.name = name
    }

    enum CodingKeys: String, CodingKey {
        case appID = "app_id"
        case launchPath = "launch_path"
        case name
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        appID = try c.decode(String.self, forKey: .appID)
        launchPath = try c.decodeIfPresent(String.self, forKey: .launchPath) ?? ""
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
    }
}

/// The core's `flash_focus_state_json` payload (camelCase).
public struct FocusSessionState: Codable, Sendable, Equatable {
    public var status: FocusSessionStatus
    public var categoryId: String
    public var categoryName: String
    public var mode: FocusBlockMode
    public var startedAtMs: Int64
    public var endsAtMs: Int64
    public var pausedAtMs: Int64
    public var snoozeUntilMs: Int64
    public var remainingSeconds: Int64
    public var snoozeRemainingSeconds: Int64
    public var snoozePolicy: FocusSnoozePolicy
    public var apps: [String]
    public var urls: [String]
    public var restoreApps: [FocusRestoreApp]
    public var pairDimmer: Bool
    public var pairAmbient: Bool
    public var pairPomodoro: Bool
    public var statusTitle: String
    public var statusSubtitle: String

    public static let idle = FocusSessionState()

    public init(
        status: FocusSessionStatus = .idle, categoryId: String = "", categoryName: String = "",
        mode: FocusBlockMode = .block,
        startedAtMs: Int64 = 0, endsAtMs: Int64 = 0, pausedAtMs: Int64 = 0, snoozeUntilMs: Int64 = 0,
        remainingSeconds: Int64 = 0, snoozeRemainingSeconds: Int64 = 0, snoozePolicy: FocusSnoozePolicy = .fiveMinutes,
        apps: [String] = [], urls: [String] = [], restoreApps: [FocusRestoreApp] = [], pairDimmer: Bool = false,
        pairAmbient: Bool = false, pairPomodoro: Bool = false, statusTitle: String = "", statusSubtitle: String = ""
    ) {
        self.status = status
        self.categoryId = categoryId
        self.categoryName = categoryName
        self.mode = mode
        self.startedAtMs = startedAtMs
        self.endsAtMs = endsAtMs
        self.pausedAtMs = pausedAtMs
        self.snoozeUntilMs = snoozeUntilMs
        self.remainingSeconds = remainingSeconds
        self.snoozeRemainingSeconds = snoozeRemainingSeconds
        self.snoozePolicy = snoozePolicy
        self.apps = apps
        self.urls = urls
        self.restoreApps = restoreApps
        self.pairDimmer = pairDimmer
        self.pairAmbient = pairAmbient
        self.pairPomodoro = pairPomodoro
        self.statusTitle = statusTitle
        self.statusSubtitle = statusSubtitle
    }

    /// Lenient: a field a newer or older core leaves out keeps its idle value.
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let idle = FocusSessionState()
        status = (try? c.decode(FocusSessionStatus.self, forKey: .status)) ?? idle.status
        categoryId = (try? c.decode(String.self, forKey: .categoryId)) ?? ""
        categoryName = (try? c.decode(String.self, forKey: .categoryName)) ?? ""
        mode = (try? c.decode(FocusBlockMode.self, forKey: .mode)) ?? idle.mode
        startedAtMs = (try? c.decode(Int64.self, forKey: .startedAtMs)) ?? 0
        endsAtMs = (try? c.decode(Int64.self, forKey: .endsAtMs)) ?? 0
        pausedAtMs = (try? c.decode(Int64.self, forKey: .pausedAtMs)) ?? 0
        snoozeUntilMs = (try? c.decode(Int64.self, forKey: .snoozeUntilMs)) ?? 0
        remainingSeconds = (try? c.decode(Int64.self, forKey: .remainingSeconds)) ?? 0
        snoozeRemainingSeconds = (try? c.decode(Int64.self, forKey: .snoozeRemainingSeconds)) ?? 0
        snoozePolicy = (try? c.decode(FocusSnoozePolicy.self, forKey: .snoozePolicy)) ?? idle.snoozePolicy
        apps = (try? c.decode([String].self, forKey: .apps)) ?? []
        urls = (try? c.decode([String].self, forKey: .urls)) ?? []
        restoreApps = (try? c.decode([FocusRestoreApp].self, forKey: .restoreApps)) ?? []
        pairDimmer = (try? c.decode(Bool.self, forKey: .pairDimmer)) ?? false
        pairAmbient = (try? c.decode(Bool.self, forKey: .pairAmbient)) ?? false
        pairPomodoro = (try? c.decode(Bool.self, forKey: .pairPomodoro)) ?? false
        statusTitle = (try? c.decode(String.self, forKey: .statusTitle)) ?? ""
        statusSubtitle = (try? c.decode(String.self, forKey: .statusSubtitle)) ?? ""
    }

    /// `mm:ss` (or `h:mm:ss`) of what is left; the snooze's own clock while snoozed.
    public var countdownText: String {
        Self.clock(status == .snoozed ? snoozeRemainingSeconds : remainingSeconds)
    }

    public static func clock(_ seconds: Int64) -> String {
        let total = max(0, seconds)
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let secs = total % 60
        let mmss = String(format: "%02d:%02d", minutes, secs)
        return hours > 0 ? "\(hours):\(mmss)" : mmss
    }
}

/// Replies that end a session (`complete`, `toggle`, `tick`) carry the apps to reopen and the new
/// state; `toggle` also says which way it went and `tick` whether the timer ran out.
public struct FocusTransition: Decodable, Sendable, Equatable {
    public var action: String?
    public var completed: Bool?
    public var restoreApps: [FocusRestoreApp]
    public var state: FocusSessionState

    enum CodingKeys: String, CodingKey { case action, completed, restoreApps, state }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        action = try? c.decode(String.self, forKey: .action)
        completed = try? c.decode(Bool.self, forKey: .completed)
        restoreApps = (try? c.decode([FocusRestoreApp].self, forKey: .restoreApps)) ?? []
        state = (try? c.decode(FocusSessionState.self, forKey: .state)) ?? .idle
    }
}

/// A reusable Focus category (snake_case in the core, as written to export files).
public struct FocusCategory: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    public var name: String
    public var mode: FocusBlockMode
    public var apps: [String]
    public var urls: [String]
    public var pairDimmer: Bool
    public var pairAmbient: Bool
    public var pairPomodoro: Bool
    public var updatedAtMs: Int64

    public init(
        id: String = "", name: String, mode: FocusBlockMode = .block, apps: [String] = [], urls: [String] = [],
        pairDimmer: Bool = false, pairAmbient: Bool = false, pairPomodoro: Bool = false, updatedAtMs: Int64 = 0
    ) {
        self.id = id
        self.name = name
        self.mode = mode
        self.apps = apps
        self.urls = urls
        self.pairDimmer = pairDimmer
        self.pairAmbient = pairAmbient
        self.pairPomodoro = pairPomodoro
        self.updatedAtMs = updatedAtMs
    }

    enum CodingKeys: String, CodingKey {
        case id, name, mode, apps, urls
        case pairDimmer = "pair_dimmer"
        case pairAmbient = "pair_ambient"
        case pairPomodoro = "pair_pomodoro"
        case updatedAtMs = "updated_at_ms"
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        mode = (try? c.decode(FocusBlockMode.self, forKey: .mode)) ?? .block
        apps = (try? c.decode([String].self, forKey: .apps)) ?? []
        urls = (try? c.decode([String].self, forKey: .urls)) ?? []
        pairDimmer = (try? c.decode(Bool.self, forKey: .pairDimmer)) ?? false
        pairAmbient = (try? c.decode(Bool.self, forKey: .pairAmbient)) ?? false
        pairPomodoro = (try? c.decode(Bool.self, forKey: .pairPomodoro)) ?? false
        updatedAtMs = (try? c.decode(Int64.self, forKey: .updatedAtMs)) ?? 0
    }
}

/// Builds the command JSON the core reads and decodes its replies. JSONSerialization keeps the
/// encoding of free text (names, URLs) correct without hand-written escaping.
public enum FocusJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        var object = fields
        object["op"] = op
        return encode(object)
    }

    public static func encode(_ object: [String: Any]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]),
            let text = String(data: data, encoding: .utf8)
        else { return "{}" }
        return text
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    /// A category as the `category_save` op wants it.
    public static func categoryObject(_ category: FocusCategory) -> [String: Any] {
        [
            "id": category.id, "name": category.name, "mode": category.mode.rawValue, "apps": category.apps,
            "urls": category.urls, "pair_dimmer": category.pairDimmer, "pair_ambient": category.pairAmbient,
            "pair_pomodoro": category.pairPomodoro,
        ]
    }

    /// A Bool field of a small reply object such as `{"blocked": true}`.
    public static func flag(_ key: String, in json: String) -> Bool {
        guard let data = json.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return false }
        return object[key] as? Bool ?? false
    }

    /// A String field of a small reply object such as `{"json": "..."}`.
    public static func string(_ key: String, in json: String) -> String? {
        guard let data = json.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return nil }
        return object[key] as? String
    }
}
