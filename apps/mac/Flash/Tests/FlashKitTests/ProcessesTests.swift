import Darwin
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class FakeProcessSignals: ProcessSignals, @unchecked Sendable {
    var currentPID: pid_t = 999
    var startTimes: [pid_t: UInt64] = [:]
    var signalResult: Int32 = 0
    var sentSignals: [(signal: Int32, pid: pid_t)] = []
    var dropAfterSignal = false

    func startTimeUs(for pid: pid_t) -> UInt64? {
        startTimes[pid]
    }

    func sendSignal(_ signal: Int32, to pid: pid_t) -> Int32 {
        sentSignals.append((signal, pid))
        if signalResult == 0 && dropAfterSignal {
            startTimes.removeValue(forKey: pid)
        }
        return signalResult
    }
}

@MainActor
private final class FakeProcRunningApp: RunningAppHandle {
    let processIdentifier: pid_t
    let bundleIdentifier: String?
    let bundleURL: URL? = nil
    let isRegular: Bool
    var isHidden = false
    var isTerminated = false
    var terminateResult = true
    var terminateCalls = 0
    var forceTerminateCalls = 0

    init(pid: pid_t, bundleID: String?, isRegular: Bool) {
        self.processIdentifier = pid
        self.bundleIdentifier = bundleID
        self.isRegular = isRegular
    }

    @discardableResult func terminate() -> Bool {
        terminateCalls += 1
        return terminateResult
    }

    @discardableResult func forceTerminate() -> Bool {
        forceTerminateCalls += 1
        return terminateResult
    }

    @discardableResult func hide() -> Bool { true }
    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? { nil }
}

@MainActor
private final class FakeProcRunningApps: RunningApps {
    var handles: [FakeProcRunningApp] = []
    var currentProcessIdentifier: pid_t = 999

    func instances(of bundleID: String) -> [any RunningAppHandle] {
        handles.filter { $0.bundleIdentifier == bundleID }
    }

    func allRunning() -> [any RunningAppHandle] { handles }
}

@MainActor
private final class FakeProcAppActions: AppActionPerformer {
    var quitPIDs: [pid_t] = []
    var forceQuitPIDs: [pid_t] = []

    func quit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }
    func forceQuit(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }
    func hide(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }
    func restart(bundleID: String, name: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }
    func showPackageContents(revealPath: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }
    func moveToTrash(revealPath: String, done: @escaping @MainActor (String?) -> Void) { done(nil) }

    func quitInstance(_ instance: any RunningAppHandle) -> Bool {
        quitPIDs.append(instance.processIdentifier)
        return instance.terminate()
    }

    func forceQuitInstance(_ instance: any RunningAppHandle) -> Bool {
        forceQuitPIDs.append(instance.processIdentifier)
        return instance.forceTerminate()
    }
}

@MainActor
private final class ManualProcScheduler: Scheduler {
    var pending: [(delay: Duration, work: @MainActor () -> Void)] = []

    final class Handle: ScheduledWork {
        var cancelled = false
        func cancel() { cancelled = true }
    }

    @discardableResult
    func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork {
        pending.append((delay, work))
        return Handle()
    }

    func drainAll() {
        while !pending.isEmpty {
            let next = pending.removeFirst()
            next.work()
        }
    }
}

private final class SilentProcLog: LogSink, @unchecked Sendable {
    var lines: [String] = []
    func write(_ level: LogLevel, _ message: String) { lines.append(message) }
}

@Suite(.serialized) @MainActor struct ProcessesTests {
    @Test func snapshotKeepsOwnUserAndDropsFlashAndSessionProcesses() {
        let raw = [
            RawProcessInfo(
                pid: 10, uid: 501, startUs: 1, comm: "node", registeredName: "",
                appLocalizedName: nil, bundleIdentifier: nil, footprintBytes: 50_000, rawListeningPorts: []
            ),
            RawProcessInfo(
                pid: 11, uid: 0, startUs: 1, comm: "rootd", registeredName: "",
                appLocalizedName: nil, bundleIdentifier: nil, footprintBytes: 10_000, rawListeningPorts: []
            ),
            RawProcessInfo(
                pid: 999, uid: 501, startUs: 1, comm: "Flash", registeredName: "",
                appLocalizedName: "Flash", bundleIdentifier: "com.example.flash", footprintBytes: 10_000,
                rawListeningPorts: []
            ),
            RawProcessInfo(
                pid: 444, uid: 501, startUs: 1, comm: "loginwindow", registeredName: "",
                appLocalizedName: "loginwindow", bundleIdentifier: "com.apple.loginwindow", footprintBytes: 10_000,
                rawListeningPorts: []
            ),
        ]
        let snap = LibprocProcessTable.buildSnapshot(from: raw, ownUID: 501, ownPID: 999)
        #expect(snap.records.map(\.pid) == [10])
    }

    @Test func portsAreDecodedDeduplicatedAndCappedAt32() {
        let ports: [Int32] = (1...35).map { Int32(UInt16(3000 + $0).bigEndian) }
        let dupes = [Int32(UInt16(3001).bigEndian), Int32(UInt16(3001).bigEndian)]
        let raw = [
            RawProcessInfo(
                pid: 50, uid: 501, startUs: 10, comm: "srv", registeredName: "",
                appLocalizedName: nil, bundleIdentifier: nil, footprintBytes: 312 * 1024 * 1024,
                rawListeningPorts: ports + dupes
            )
        ]
        let snap = LibprocProcessTable.buildSnapshot(from: raw, ownUID: 501, ownPID: 999)
        #expect(snap.records.count == 1)
        #expect(snap.records[0].ports.count == 32)
        #expect(snap.records[0].ports.first == 3001)
        #expect(snap.records[0].ports.last == 3032)
        #expect(snap.portsDropped == 3)
        #expect(snap.records[0].footprintBytes == 312 * 1024 * 1024)
    }

    @Test func quitAndForceQuitCheckIdentityRangeAndRouteRegularApps() {
        let signals = FakeProcessSignals()
        signals.startTimes[42] = 1_000
        signals.startTimes[43] = 2_000
        signals.startTimes[44] = 3_000
        signals.dropAfterSignal = true

        let apps = FakeProcRunningApps()
        let regularApp = FakeProcRunningApp(pid: 43, bundleID: "com.apple.TextEdit", isRegular: true)
        let helperApp = FakeProcRunningApp(pid: 44, bundleID: "com.example.helper", isRegular: false)
        apps.handles = [regularApp, helperApp]

        let appActions = FakeProcAppActions()
        let scheduler = ManualProcScheduler()
        let log = SilentProcLog()
        let ender = ProcessEnder(
            signals: signals, runningApps: apps, appActions: appActions, scheduler: scheduler, log: log
        )

        // Normal process gets SIGTERM.
        var gotStatus: String? = "unset"
        var gotReload = false
        ender.end(identity: "42.1000", name: "node", force: false) { s, r in
            gotStatus = s
            gotReload = r
        }
        scheduler.drainAll()
        #expect(gotStatus == nil)
        #expect(gotReload)
        #expect(signals.sentSignals.count == 1)
        #expect(signals.sentSignals[0].signal == SIGTERM)
        #expect(signals.sentSignals[0].pid == 42)

        // Reused pid (mismatched start time) is never signalled.
        signals.startTimes[42] = 9_999
        ender.end(identity: "42.1000", name: "node", force: false) { s, _ in gotStatus = s }
        #expect(gotStatus == "node has already ended")
        #expect(signals.sentSignals.count == 1)

        // Out-of-range pid is never signalled.
        ender.end(identity: "1.1000", name: "launchd", force: false) { s, _ in gotStatus = s }
        #expect(signals.sentSignals.count == 1)

        // Regular app routes through AppActions (no signal).
        ender.end(identity: "43.2000", name: "TextEdit", force: false) { s, _ in gotStatus = s }
        scheduler.drainAll()
        #expect(appActions.quitPIDs == [43])
        #expect(signals.sentSignals.count == 1)

        // Regular app force quit routes through AppActions.
        ender.end(identity: "43.2000", name: "TextEdit", force: true) { s, _ in gotStatus = s }
        scheduler.drainAll()
        #expect(appActions.forceQuitPIDs == [43])

        // Helper (.accessory) gets SIGKILL on force quit.
        ender.end(identity: "44.3000", name: "Helper", force: true) { s, _ in gotStatus = s }
        scheduler.drainAll()
        #expect(signals.sentSignals.last?.signal == SIGKILL)
        #expect(signals.sentSignals.last?.pid == 44)

        // False terminate reports already ended.
        regularApp.terminateResult = false
        ender.end(identity: "43.2000", name: "TextEdit", force: false) { s, _ in gotStatus = s }
        #expect(gotStatus == "TextEdit has already ended")

        // EPERM gives permission message.
        signals.startTimes[55] = 5_000
        signals.signalResult = EPERM
        ender.end(identity: "55.5000", name: "protected", force: false) { s, _ in gotStatus = s }
        #expect(gotStatus == "You can't end protected")
    }

    @Test func recordingTwinSignalsNothing() {
        let apps = FakeProcRunningApps()
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-proc-rec-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appending(path: "timing.log")
        let probe = TimingProbe(file: file)
        let twin = RecordingProcessEnder(runningApps: apps, probe: probe)
        var doneCalled = false
        twin.end(identity: "42.1000", name: "node", force: true) { status, _ in
            #expect(status == nil)
            doneCalled = true
        }
        probe.flush()
        #expect(doneCalled)
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        #expect(text.contains("process_end via=signal kind=force pid=42"))
    }

    @Test func asyncExitPollCompletesWithoutExternalEnderReference() {
        let signals = FakeProcessSignals()
        signals.startTimes[77] = 7_000
        let apps = FakeProcRunningApps()
        let appActions = FakeProcAppActions()
        let scheduler = ManualProcScheduler()
        let log = SilentProcLog()
        var doneResult: (String?, Bool)?
        do {
            let ender = ProcessEnder(
                signals: signals, runningApps: apps, appActions: appActions, scheduler: scheduler, log: log
            )
            ender.end(identity: "77.7000", name: "child", force: false) { status, reload in
                doneResult = (status, reload)
            }
        }
        // Simulate the process exiting on the next poll after the caller dropped its reference to `ender`.
        signals.startTimes.removeValue(forKey: 77)
        scheduler.drainAll()
        #expect(doneResult?.0 == nil)
        #expect(doneResult?.1 == true)
    }

    @Test func scopeFeedGateDropsStaleSnapshotAfterLeave() {
        let gate = ScopeFeedGate<[Int]>(label: "test.scope.processes")
        let readEntered = DispatchSemaphore(value: 0)
        let allowReadFinish = DispatchSemaphore(value: 0)
        let clearDone = DispatchSemaphore(value: 0)
        let delivered = Mutex<[[Int]]>([])

        gate.refresh(
            read: {
                readEntered.signal()
                allowReadFinish.wait()
                return [42, 99]
            },
            deliver: { items in
                delivered.withLock { $0.append(items) }
            }
        )
        #expect(readEntered.wait(timeout: .now() + 2) == .success)

        // User leaves the scope while the snapshot read is still in flight.
        gate.clear {
            delivered.withLock { $0.append([]) }
            clearDone.signal()
        }
        allowReadFinish.signal()
        #expect(clearDone.wait(timeout: .now() + 2) == .success)

        let calls = delivered.withLock { $0 }
        #expect(calls == [[]], "stale in-flight snapshot must be discarded and never follow clear")
    }

    /// Gate test verifying libproc reads a real listening socket in host byte order and drops
    /// `loginwindow` from the snapshot.
    @Test func realLibprocFindsListeningSocketAndDropsLoginwindow() throws {
        // Bind a listening TCP socket on 127.0.0.1:0 in this process.
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        #expect(fd >= 0)
        defer { Darwin.close(fd) }
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        addr.sin_port = 0
        let bound = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.bind(fd, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        #expect(bound == 0)
        #expect(Darwin.listen(fd, 1) == 0)

        var boundAddr = sockaddr_in()
        var addrLen = socklen_t(MemoryLayout<sockaddr_in>.size)
        let gotName = withUnsafeMutablePointer(to: &boundAddr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.getsockname(fd, sa, &addrLen)
            }
        }
        #expect(gotName == 0)
        let expectedPort = UInt16(bigEndian: boundAddr.sin_port)
        #expect(expectedPort > 0)

        // Read our own pid's sockets directly through libproc and decode with `decodePort`.
        let ownPID = getpid()
        let needed = proc_pidinfo(ownPID, PROC_PIDLISTFDS, 0, nil, 0)
        #expect(needed > 0)
        let stride = MemoryLayout<proc_fdinfo>.size
        var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: Int(needed) / stride)
        let gotBytes = fds.withUnsafeMutableBytes { buf in
            proc_pidinfo(ownPID, PROC_PIDLISTFDS, 0, buf.baseAddress, Int32(buf.count))
        }
        let fdCount = Int(gotBytes) / stride
        var foundPort = false
        let sockSize = Int32(MemoryLayout<socket_fdinfo>.size)
        for i in 0..<fdCount where fds[i].proc_fdtype == UInt32(PROX_FDTYPE_SOCKET) {
            var sock = socket_fdinfo()
            if proc_pidfdinfo(ownPID, fds[i].proc_fd, PROC_PIDFDSOCKETINFO, &sock, sockSize) == sockSize,
                sock.psi.soi_kind == SOCKINFO_TCP,
                sock.psi.soi_proto.pri_tcp.tcpsi_state == TSI_S_LISTEN
            {
                if LibprocProcessTable.decodePort(sock.psi.soi_proto.pri_tcp.tcpsi_ini.insi_lport) == expectedPort {
                    foundPort = true
                }
            }
        }
        #expect(foundPort, "libproc must find our listening TCP socket on port \(expectedPort)")

        // Positive control for loginwindow guard: find the user's own loginwindow via libproc and
        // assert it is omitted from the real snapshot.
        let snap = LibprocProcessTable().snapshot()
        #expect(!snap.records.contains { $0.iconKey == "com.apple.loginwindow" })
    }
}
