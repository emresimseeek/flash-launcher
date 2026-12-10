import CoreGraphics
import Foundation

/// Checks and requests macOS Screen Recording consent behind a testable protocol.
public protocol ScreenCaptureAccess: Sendable {
    var isGranted: Bool { get }
    @discardableResult
    func request() -> Bool
}

/// Live `CGPreflightScreenCaptureAccess` / `CGRequestScreenCaptureAccess` access check.
public struct SystemScreenCaptureAccess: ScreenCaptureAccess {
    public init() {}

    public var isGranted: Bool { CGPreflightScreenCaptureAccess() }

    @discardableResult
    public func request() -> Bool { CGRequestScreenCaptureAccess() }
}

/// Inert access stub used in `--system-runner record` so tests never touch Screen Recording TCC.
public struct GrantedScreenCaptureAccess: ScreenCaptureAccess {
    public init() {}

    public var isGranted: Bool { true }

    @discardableResult
    public func request() -> Bool { true }
}

/// Switch controlling whether capture runs require Screen Recording preflight before invoking
/// `capture:*`. Both branches (`true` and `false`) stay compiled and tested.
public enum CapturePreflightSwitch {
    public static let defaultRequiresPreflight = true
}
