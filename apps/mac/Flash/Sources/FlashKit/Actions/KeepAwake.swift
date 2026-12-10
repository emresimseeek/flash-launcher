import Foundation
import IOKit.pwr_mgt

/// Manages the OS keep-awake power assertion; replaced by `RecordingKeepAwake` under
/// `--system-runner record`.
@MainActor
public protocol KeepAwakeController: AnyObject {
    func apply(active: Bool, keepDisplay: Bool, timeoutSeconds: Int?)
    func releaseAll()
}

/// Low-level IOKit power assertion calls; faked in logic tests.
public protocol PowerAssertions: AnyObject, Sendable {
    func create(type: String, name: String, timeoutSeconds: Int?) -> (IOReturn, IOPMAssertionID)
    func release(_ id: IOPMAssertionID) -> IOReturn
}

/// Live `PowerAssertions` backed by `IOPMAssertionCreateWithProperties` and `IOPMAssertionRelease`.
public final class IOKitPowerAssertions: PowerAssertions {
    public init() {}

    public func create(type: String, name: String, timeoutSeconds: Int?) -> (IOReturn, IOPMAssertionID) {
        var props: [String: Any] = [
            kIOPMAssertionTypeKey as String: type,
            kIOPMAssertionNameKey as String: name,
            kIOPMAssertionLevelKey as String: kIOPMAssertionLevelOn,
        ]
        if let timeoutSeconds, timeoutSeconds > 0 {
            props[kIOPMAssertionTimeoutKey as String] = timeoutSeconds
            props[kIOPMAssertionTimeoutActionKey as String] = kIOPMAssertionTimeoutActionRelease as String
        }
        var assertionID = IOPMAssertionID(kIOPMNullAssertionID)
        let status = IOPMAssertionCreateWithProperties(props as CFDictionary, &assertionID)
        return (status, assertionID)
    }

    public func release(_ id: IOPMAssertionID) -> IOReturn {
        IOPMAssertionRelease(id)
    }
}

/// Live keep-awake controller using IOKit assertions with OS-enforced timeouts.
@MainActor
public final class IOKitKeepAwake: KeepAwakeController {
    public static let assertionName = "Flash Keep Awake"
    public static let displayAssertionType = kIOPMAssertPreventUserIdleDisplaySleep as String
    public static let systemAssertionType = kIOPMAssertPreventUserIdleSystemSleep as String

    private let assertions: PowerAssertions
    private let log: LogSink
    private var currentID: IOPMAssertionID?
    private var currentDisplay: Bool?
    private var currentTimeout: Int?

    public init(assertions: PowerAssertions = IOKitPowerAssertions(), log: LogSink) {
        self.assertions = assertions
        self.log = log
    }

    public func apply(active: Bool, keepDisplay: Bool, timeoutSeconds: Int?) {
        if !active {
            releaseAll()
            return
        }
        if currentID != nil && currentDisplay == keepDisplay && currentTimeout == timeoutSeconds {
            return
        }
        if let old = currentID {
            _ = assertions.release(old)
            currentID = nil
        }
        let type = keepDisplay ? Self.displayAssertionType : Self.systemAssertionType
        let (status, id) = assertions.create(type: type, name: Self.assertionName, timeoutSeconds: timeoutSeconds)
        if status == kIOReturnSuccess {
            currentID = id
            currentDisplay = keepDisplay
            currentTimeout = timeoutSeconds
        }
        let timed = (timeoutSeconds != nil) ? 1 : 0
        log.write(.info, "keep_awake on display=\(keepDisplay ? 1 : 0) timed=\(timed) status=\(status)")
    }

    public func releaseAll() {
        guard let id = currentID else { return }
        let status = assertions.release(id)
        let display = (currentDisplay == true) ? 1 : 0
        let timed = (currentTimeout != nil) ? 1 : 0
        currentID = nil
        currentDisplay = nil
        currentTimeout = nil
        log.write(.info, "keep_awake off display=\(display) timed=\(timed) status=\(status)")
    }
}

/// Recording twin for `--system-runner record`: writes `keep_awake on|off` to the timing file and
/// never takes a real power assertion.
@MainActor
public final class RecordingKeepAwake: KeepAwakeController {
    private let probe: TimingProbe
    private var isActive = false
    private var lastDisplay = false
    private var lastTimeout: Int?

    public init(probe: TimingProbe) {
        self.probe = probe
    }

    public func apply(active: Bool, keepDisplay: Bool, timeoutSeconds: Int?) {
        if !active {
            releaseAll()
            return
        }
        if isActive && lastDisplay == keepDisplay && lastTimeout == timeoutSeconds {
            return
        }
        isActive = true
        lastDisplay = keepDisplay
        lastTimeout = timeoutSeconds
        probe.write("keep_awake on timeout_s=\(timeoutSeconds ?? 0) display=\(keepDisplay ? 1 : 0)")
    }

    public func releaseAll() {
        guard isActive else { return }
        isActive = false
        lastTimeout = nil
        probe.write("keep_awake off")
    }
}
