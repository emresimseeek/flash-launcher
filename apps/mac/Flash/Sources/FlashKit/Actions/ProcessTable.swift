import AppKit
import Darwin
import FlashCore
import Foundation

/// Reads a snapshot of the current user's running processes and their listening TCP ports.
public protocol ProcessTable: AnyObject, Sendable {
    func snapshot() -> ProcessSnapshot
}

/// Result of one process snapshot read, including counts for privacy-safe logging.
public struct ProcessSnapshot: Sendable, Equatable {
    public let records: [ProcessRecord]
    public let listenerCount: Int
    public let portsDropped: Int

    public init(records: [ProcessRecord], listenerCount: Int, portsDropped: Int) {
        self.records = records
        self.listenerCount = listenerCount
        self.portsDropped = portsDropped
    }
}

/// One raw process entry read from libproc, separated so logic tests can exercise filtering and
/// deduplication without invoking kernel calls.
public struct RawProcessInfo: Sendable {
    public let pid: pid_t
    public let uid: uid_t
    public let startUs: UInt64
    public let comm: String
    public let registeredName: String
    public let appLocalizedName: String?
    public let bundleIdentifier: String?
    public let footprintBytes: UInt64
    public let rawListeningPorts: [Int32]

    public init(
        pid: pid_t,
        uid: uid_t,
        startUs: UInt64,
        comm: String,
        registeredName: String,
        appLocalizedName: String?,
        bundleIdentifier: String?,
        footprintBytes: UInt64,
        rawListeningPorts: [Int32]
    ) {
        self.pid = pid
        self.uid = uid
        self.startUs = startUs
        self.comm = comm
        self.registeredName = registeredName
        self.appLocalizedName = appLocalizedName
        self.bundleIdentifier = bundleIdentifier
        self.footprintBytes = footprintBytes
        self.rawListeningPorts = rawListeningPorts
    }
}

/// Reads running processes and their listening TCP ports via libproc (`proc_listpids`,
/// `proc_pidinfo`, `proc_pidfdinfo`, `proc_pid_rusage`).
public final class LibprocProcessTable: ProcessTable {
    /// Session processes whose termination ends the login session without launchd restart.
    public static let sessionBundleIDs: Set<String> = [
        // Ending loginwindow logs the user out immediately with no launchd KeepAlive recovery.
        "com.apple.loginwindow"
    ]

    /// Core cap on listening ports kept per process record.
    public static let maxPortsPerProcess = 32
    /// Core cap on total process records sent in one snapshot.
    public static let maxProcesses = 4096

    public init() {}

    public func snapshot() -> ProcessSnapshot {
        let ownUID = getuid()
        let ownPID = getpid()
        let rawList = readAllRawProcesses(ownUID: ownUID, ownPID: ownPID)
        return Self.buildSnapshot(from: rawList, ownUID: ownUID, ownPID: ownPID)
    }

    /// Converts a raw `insi_lport` (network byte order) to host byte order.
    public static func decodePort(_ rawPort: Int32) -> UInt16 {
        UInt16(bigEndian: UInt16(truncatingIfNeeded: rawPort))
    }

    /// Filters, deduplicates ports, drops session processes and builds the snapshot.
    public static func buildSnapshot(
        from rawList: [RawProcessInfo],
        ownUID: uid_t,
        ownPID: pid_t
    ) -> ProcessSnapshot {
        var records: [ProcessRecord] = []
        records.reserveCapacity(min(rawList.count, maxProcesses))
        var seenIdentities = Set<String>()
        seenIdentities.reserveCapacity(min(rawList.count, maxProcesses))
        var listenerCount = 0
        var portsDropped = 0

        for raw in rawList {
            guard raw.uid == ownUID, raw.pid != ownPID, raw.pid >= 2 else { continue }
            guard seenIdentities.insert("\(raw.pid).\(raw.startUs)").inserted else { continue }
            if let bundleID = raw.bundleIdentifier, sessionBundleIDs.contains(bundleID) {
                continue
            }
            let displayName =
                raw.appLocalizedName.flatMap { $0.isEmpty ? nil : $0 }
                ?? (raw.registeredName.isEmpty ? raw.comm : raw.registeredName)
            guard !displayName.isEmpty else { continue }

            var uniquePorts = Set<UInt16>()
            for rawPort in raw.rawListeningPorts {
                let port = decodePort(rawPort)
                if port > 0 { uniquePorts.insert(port) }
            }
            var sortedPorts = uniquePorts.sorted()
            if sortedPorts.count > maxPortsPerProcess {
                portsDropped += sortedPorts.count - maxPortsPerProcess
                sortedPorts = Array(sortedPorts.prefix(maxPortsPerProcess))
            }
            if !sortedPorts.isEmpty { listenerCount += 1 }

            records.append(
                ProcessRecord(
                    pid: UInt32(raw.pid),
                    startUs: raw.startUs,
                    footprintBytes: raw.footprintBytes,
                    name: displayName,
                    iconKey: raw.bundleIdentifier ?? "",
                    ports: sortedPorts
                )
            )
            if records.count >= maxProcesses { break }
        }
        return ProcessSnapshot(
            records: records,
            listenerCount: listenerCount,
            portsDropped: portsDropped
        )
    }

    private static let microsecondsPerSecond: UInt64 = 1_000_000
    private static let pidBufferHeadroom = 64
    private static let fdBufferHeadroom = 16

    /// Reads the start time in Unix microseconds for `pid`, or nil if the process is gone.
    public static func startTimeUs(for pid: pid_t) -> UInt64? {
        var bsd = proc_bsdinfo()
        let size = Int32(MemoryLayout<proc_bsdinfo>.size)
        let got = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, size)
        guard got == size else { return nil }
        return bsd.pbi_start_tvsec &* Self.microsecondsPerSecond &+ bsd.pbi_start_tvusec
    }

    private func readAllRawProcesses(ownUID: uid_t, ownPID: pid_t) -> [RawProcessInfo] {
        let initialBytes = proc_listpids(UInt32(PROC_ALL_PIDS), 0, nil, 0)
        guard initialBytes > 0 else { return [] }
        let capacity = Int(initialBytes) / MemoryLayout<pid_t>.size + Self.pidBufferHeadroom
        var pids = [pid_t](repeating: 0, count: capacity)
        let filledBytes = pids.withUnsafeMutableBytes { buf -> Int32 in
            proc_listpids(UInt32(PROC_ALL_PIDS), 0, buf.baseAddress, Int32(buf.count))
        }
        guard filledBytes > 0 else { return [] }
        let count = Int(filledBytes) / MemoryLayout<pid_t>.size

        var result: [RawProcessInfo] = []
        result.reserveCapacity(count)
        let bsdSize = Int32(MemoryLayout<proc_bsdinfo>.size)

        for i in 0..<count {
            let pid = pids[i]
            guard pid >= 2, pid != ownPID else { continue }
            var bsd = proc_bsdinfo()
            guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, bsdSize) == bsdSize else { continue }
            guard bsd.pbi_uid == ownUID else { continue }

            let comm = cString(from: bsd.pbi_comm)
            let regName = cString(from: bsd.pbi_name)
            let startUs = bsd.pbi_start_tvsec &* Self.microsecondsPerSecond &+ bsd.pbi_start_tvusec
            let app = NSRunningApplication(processIdentifier: pid)
            let footprint = readFootprint(pid: pid)
            let ports = readListeningPorts(pid: pid)

            result.append(
                RawProcessInfo(
                    pid: pid,
                    uid: bsd.pbi_uid,
                    startUs: startUs,
                    comm: comm,
                    registeredName: regName,
                    appLocalizedName: app?.localizedName,
                    bundleIdentifier: app?.bundleIdentifier,
                    footprintBytes: footprint,
                    rawListeningPorts: ports
                )
            )
        }
        return result
    }

    private func readFootprint(pid: pid_t) -> UInt64 {
        var rusage = rusage_info_v4()
        let ok = withUnsafeMutablePointer(to: &rusage) { ptr -> Int32 in
            ptr.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { rebound in
                proc_pid_rusage(pid, RUSAGE_INFO_V4, rebound)
            }
        }
        return ok == 0 ? rusage.ri_phys_footprint : 0
    }

    private func readListeningPorts(pid: pid_t) -> [Int32] {
        let needed = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, nil, 0)
        guard needed > 0 else { return [] }
        let fdStride = MemoryLayout<proc_fdinfo>.size
        let fdCount = Int(needed) / fdStride + Self.fdBufferHeadroom
        var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: fdCount)
        let gotBytes = fds.withUnsafeMutableBytes { buf -> Int32 in
            proc_pidinfo(pid, PROC_PIDLISTFDS, 0, buf.baseAddress, Int32(buf.count))
        }
        guard gotBytes > 0 else { return [] }
        let actualCount = Int(gotBytes) / fdStride
        let sockSize = Int32(MemoryLayout<socket_fdinfo>.size)

        var ports: [Int32] = []
        for i in 0..<actualCount {
            let fd = fds[i]
            guard fd.proc_fdtype == UInt32(PROX_FDTYPE_SOCKET) else { continue }
            var sock = socket_fdinfo()
            guard proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDSOCKETINFO, &sock, sockSize) == sockSize else {
                continue
            }
            guard sock.psi.soi_kind == SOCKINFO_TCP else { continue }
            guard sock.psi.soi_proto.pri_tcp.tcpsi_state == TSI_S_LISTEN else { continue }
            ports.append(sock.psi.soi_proto.pri_tcp.tcpsi_ini.insi_lport)
        }
        return ports
    }

    private func cString<T>(from tuple: T) -> String {
        withUnsafeBytes(of: tuple) { raw in
            let bytes = raw.prefix { $0 != 0 }
            return String(decoding: bytes, as: UTF8.self)
        }
    }
}
