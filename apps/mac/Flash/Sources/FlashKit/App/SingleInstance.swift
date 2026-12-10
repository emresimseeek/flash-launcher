import Darwin
import Foundation

/// One running process, as libproc lists it.
public struct ProcessEntry: Equatable, Sendable {
    public var pid: pid_t
    public var path: String
    public var name: String
    /// The owner, or nil when it cannot be read (another user's process may not be).
    public var uid: uid_t?

    public init(pid: pid_t, path: String, name: String, uid: uid_t? = nil) {
        self.pid = pid
        self.path = path
        self.name = name
        self.uid = uid
    }
}

/// Another Flash is any other process of this user whose executable ends in
/// `/Contents/MacOS/Flash` or whose name is `Flash`, so a bare `swift run` binary counts too.
/// Another user's Flash (fast user switching) has its own data folder and its own session's
/// hotkeys, so it is not one.
public func otherFlashRunning(in processes: [ProcessEntry], ownPID: pid_t, ownUID: uid_t = getuid()) -> Bool {
    processes.contains { entry in
        entry.pid != ownPID && entry.uid == ownUID
            && (entry.path.hasSuffix("/Contents/MacOS/Flash") || entry.name == "Flash")
    }
}

/// Spare pid slots for processes started between the two `proc_listpids` calls.
private let pidListSlack = 32
/// Matches libproc's `PROC_PIDPATHINFO_MAXSIZE` (`4 * MAXPATHLEN`, `sys/proc_info.h`).
private let procPidPathMaxBytes = 4 * Int(MAXPATHLEN)
/// Large enough for any macOS process name returned by `proc_name`.
private let procNameBufferBytes = 256

/// Every process, read with libproc. Not `NSRunningApplication`: its list "will only change when
/// the main run loop is run" (NSRunningApplication.h).
public func liveProcesses() -> [ProcessEntry] {
    let needed = proc_listpids(UInt32(PROC_ALL_PIDS), 0, nil, 0)
    guard needed > 0 else { return [] }
    var pids = [pid_t](repeating: 0, count: Int(needed) / MemoryLayout<pid_t>.size + pidListSlack)
    let filled = pids.withUnsafeMutableBytes { buffer in
        proc_listpids(UInt32(PROC_ALL_PIDS), 0, buffer.baseAddress, Int32(buffer.count))
    }
    guard filled > 0 else { return [] }
    var out: [ProcessEntry] = []
    var pathBuffer = [CChar](repeating: 0, count: procPidPathMaxBytes)
    var nameBuffer = [CChar](repeating: 0, count: procNameBufferBytes)
    for pid in pids.prefix(Int(filled) / MemoryLayout<pid_t>.size) where pid > 0 {
        let pathLength = proc_pidpath(pid, &pathBuffer, UInt32(pathBuffer.count))
        let nameLength = proc_name(pid, &nameBuffer, UInt32(nameBuffer.count))
        let path =
            pathLength > 0
            ? String(decoding: pathBuffer.prefix(Int(pathLength)).map { UInt8(bitPattern: $0) }, as: UTF8.self) : ""
        let name =
            nameLength > 0
            ? String(decoding: nameBuffer.prefix(Int(nameLength)).map { UInt8(bitPattern: $0) }, as: UTF8.self) : ""
        var bsd = proc_bsdinfo()
        let size = Int32(MemoryLayout<proc_bsdinfo>.size)
        let uid: uid_t? = proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, size) == size ? bsd.pbi_uid : nil
        out.append(ProcessEntry(pid: pid, path: path, name: name, uid: uid))
    }
    return out
}
