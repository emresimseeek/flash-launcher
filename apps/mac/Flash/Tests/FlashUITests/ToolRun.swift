import Foundation
import Synchronization

struct ToolOutput: Sendable {
    let status: Int32
    let stdout: String
    let stderr: String
}

/// Runs an external tool and captures its exit status, stdout and stderr.
func runTool(_ path: String, arguments: [String]) -> ToolOutput? {
    let process = Process()
    process.executableURL = URL(filePath: path)
    process.arguments = arguments
    let outPipe = Pipe()
    let errPipe = Pipe()
    process.standardOutput = outPipe
    process.standardError = errPipe
    do {
        try process.run()
    } catch {
        return nil
    }
    // Drain stderr concurrently so a full pipe buffer cannot block the child before waitUntilExit.
    let errBox = Mutex(Data())
    let group = DispatchGroup()
    group.enter()
    DispatchQueue.global(qos: .utility).async {
        let data = errPipe.fileHandleForReading.readDataToEndOfFile()
        errBox.withLock { $0 = data }
        group.leave()
    }
    let outData = outPipe.fileHandleForReading.readDataToEndOfFile()
    group.wait()
    process.waitUntilExit()
    let errData = errBox.withLock { $0 }
    return ToolOutput(
        status: process.terminationStatus,
        stdout: String(decoding: outData, as: UTF8.self),
        stderr: String(decoding: errData, as: UTF8.self))
}

/// Runs an external tool and writes its combined stdout and stderr to `outputURL`.
@discardableResult
func runTool(_ path: String, arguments: [String], writingTo outputURL: URL) -> Int32? {
    FileManager.default.createFile(atPath: outputURL.path(percentEncoded: false), contents: nil)
    guard let handle = try? FileHandle(forWritingTo: outputURL) else { return nil }
    defer { try? handle.close() }
    let process = Process()
    process.executableURL = URL(filePath: path)
    process.arguments = arguments
    process.standardOutput = handle
    process.standardError = handle
    do {
        try process.run()
    } catch {
        return nil
    }
    process.waitUntilExit()
    return process.terminationStatus
}
