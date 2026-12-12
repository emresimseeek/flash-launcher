import AppIntents
import Foundation

/// What a system Focus asked of Flash Focus: start a category, or end the session it started.
public struct FocusFilterRequest: Equatable, Sendable {
    public var isOn: Bool
    /// The category id or name typed in the filter; nil starts the first category.
    public var categoryID: String?

    public init(isOn: Bool, categoryID: String? = nil) {
        self.isOn = isOn
        self.categoryID = categoryID
    }

    /// The filter's parameters as a request; a blank category means the first one.
    public init(startsSession: Bool, category: String?) {
        let trimmed = category?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        self.init(isOn: startsSession, categoryID: trimmed.isEmpty ? nil : trimmed)
    }
}

/// Carries a Focus filter change from the intent (which the system may run on any thread) to the
/// main-actor `FocusController`, through the app's notification center.
public enum FocusFilterBridge {
    public static let notification = Notification.Name("flash.focus.filterChanged")
    static let isOnKey = "isOn"
    static let categoryKey = "category"

    public static func post(_ request: FocusFilterRequest, center: NotificationCenter = .default) {
        var info: [String: Any] = [isOnKey: request.isOn]
        if let category = request.categoryID { info[categoryKey] = category }
        center.post(name: notification, object: nil, userInfo: info)
    }

    public static func request(from note: Notification) -> FocusFilterRequest? {
        guard let isOn = note.userInfo?[isOnKey] as? Bool else { return nil }
        let category = (note.userInfo?[categoryKey] as? String).flatMap { $0.isEmpty ? nil : $0 }
        return FocusFilterRequest(isOn: isOn, categoryID: category)
    }
}

/// A Flash filter for the system Focus modes (Do Not Disturb, Work, …): turning that Focus on can
/// start a Flash Focus category, and turning it off ends the session the filter started. When the
/// Focus ends, the system runs `perform()` again with the parameters at their defaults.
public struct FlashFocusFilterIntent: SetFocusFilterIntent {
    public static let title: LocalizedStringResource = "Flash Focus"
    public static let description: IntentDescription? = IntentDescription(
        "Start a Flash Focus category while this Focus is on.")

    // Off by default: when the system Focus ends, `perform()` runs again with every parameter at
    // its default, and that call must read as "end the session".
    @Parameter(title: "Start Flash Focus", default: false)
    public var startsSession: Bool

    @Parameter(title: "Category")
    public var category: String?

    public init() {}

    public var displayRepresentation: DisplayRepresentation {
        guard startsSession else { return DisplayRepresentation(title: "Flash Focus off") }
        let name = category?.isEmpty == false ? category ?? "" : "first category"
        return DisplayRepresentation(title: "Flash Focus", subtitle: "\(name)")
    }

    public func perform() async throws -> some IntentResult {
        FocusFilterBridge.post(FocusFilterRequest(startsSession: startsSession, category: category))
        return .result()
    }
}
