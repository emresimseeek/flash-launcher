import Foundation

/// The few values the app keeps itself (the last selected settings page, the version whose
/// release notes were seen, which known-apps notes were shown). Behind a protocol so the tests and
/// the real-app suite keep them in memory and never write the user's defaults.
@MainActor
public protocol KeyValueStore: AnyObject {
    func string(forKey key: String) -> String?
    func set(_ value: String?, forKey key: String)
    /// Whether window frames may be saved by name: the standard defaults only.
    var savesWindowFrames: Bool { get }
}

/// The user's defaults domain.
@MainActor
public final class DefaultsStore: KeyValueStore {
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    public func string(forKey key: String) -> String? {
        defaults.string(forKey: key)
    }

    public func set(_ value: String?, forKey key: String) {
        if let value {
            defaults.set(value, forKey: key)
        } else {
            defaults.removeObject(forKey: key)
        }
    }

    public var savesWindowFrames: Bool { true }
}

/// Values that live as long as the process.
@MainActor
public final class MemoryStore: KeyValueStore {
    private var values: [String: String]

    public init(_ values: [String: String] = [:]) {
        self.values = values
    }

    public func string(forKey key: String) -> String? {
        values[key]
    }

    public func set(_ value: String?, forKey key: String) {
        values[key] = value
    }

    public var savesWindowFrames: Bool { false }
}
