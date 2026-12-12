import Foundation
import ServiceManagement

/// What the "Open Flash at login" switch shows.
public enum LoginItemState: Equatable, Sendable {
    case off
    case on
    /// Registered, but the user still has to approve it in System Settings.
    case needsApproval
}

/// Launch at login; a fake with `--no-login-item` and in the tests, so neither ever registers
/// Flash with the system.
@MainActor
public protocol LoginItem: AnyObject {
    var state: LoginItemState { get }
    /// Turns launch at login on or off; the error text, or nil.
    func set(_ on: Bool) -> String?
    func openSystemSettings()
}

/// `SMAppService.mainApp`. Flash never registers itself; only the switch does.
@MainActor
public final class MainAppLoginItem: LoginItem {
    public init() {}

    public static func state(for status: SMAppService.Status) -> LoginItemState {
        switch status {
        case .enabled: return .on
        // "the user needs to take action in System Settings".
        case .requiresApproval: return .needsApproval
        case .notRegistered, .notFound: return .off
        @unknown default: return .off
        }
    }

    public var state: LoginItemState { Self.state(for: SMAppService.mainApp.status) }

    public func set(_ on: Bool) -> String? {
        do {
            if on {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            return nil
        } catch {
            return "Flash could not change this (error \((error as NSError).code))"
        }
    }

    public func openSystemSettings() {
        SMAppService.openSystemSettingsLoginItems()
    }
}

/// Remembers the switch in memory and never touches the system.
@MainActor
public final class FakeLoginItem: LoginItem {
    public var state: LoginItemState = .off
    public private(set) var calls: [Bool] = []
    public var nextError: String?

    public init() {}

    public func set(_ on: Bool) -> String? {
        calls.append(on)
        if let nextError {
            self.nextError = nil
            return nextError
        }
        state = on ? .on : .off
        return nil
    }

    public func openSystemSettings() {}
}

public let loginItemSwitchShown = true
