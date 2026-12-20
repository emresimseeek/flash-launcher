import CryptoKit
import Foundation

/// Fetches a model file; faked in tests so they never touch the network.
public protocol WhisperDownloading: Sendable {
    /// Downloads `url` to a temporary file and returns its location.
    func download(_ url: URL) async throws -> URL
    /// Downloads `url` with fractional progress callbacks (`0...1`).
    func download(_ url: URL, progress: @escaping @Sendable (Double) -> Void) async throws -> URL
}

extension WhisperDownloading {
    public func download(_ url: URL, progress: @escaping @Sendable (Double) -> Void) async throws -> URL {
        _ = progress
        return try await download(url)
    }
}

private final class WhisperProgressDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let onProgress: @Sendable (Double) -> Void
    private var continuation: CheckedContinuation<(URL, URLResponse?), Error>?
    private var movedURL: URL?
    private let lock = NSLock()
    private var lastWholePercent = -1

    init(onProgress: @escaping @Sendable (Double) -> Void) {
        self.onProgress = onProgress
    }

    func waitForResult() async throws -> (URL, URLResponse?) {
        try await withCheckedThrowingContinuation { cont in
            lock.withLock { self.continuation = cont }
        }
    }

    func urlSession(
        _ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64
    ) {
        guard totalBytesExpectedToWrite > 0 else { return }
        let fraction = min(1.0, max(0.0, Double(totalBytesWritten) / Double(totalBytesExpectedToWrite)))
        let percent = Int((fraction * DictationMetrics.percentScale).rounded(.down))
        let shouldEmit = lock.withLock { () -> Bool in
            if percent > lastWholePercent {
                lastWholePercent = percent
                return true
            }
            return false
        }
        if shouldEmit { onProgress(fraction) }
    }

    func urlSession(
        _ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL
    ) {
        let kept = FileManager.default.temporaryDirectory.appending(path: "flash-whisper-\(UUID().uuidString).bin")
        do {
            try FileManager.default.moveItem(at: location, to: kept)
            lock.withLock { movedURL = kept }
        } catch {
            let cont = lock.withLock {
                let c = continuation
                continuation = nil
                return c
            }
            cont?.resume(throwing: error)
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        let (cont, url) = lock.withLock { () -> (CheckedContinuation<(URL, URLResponse?), Error>?, URL?) in
            let c = continuation
            continuation = nil
            let u = movedURL
            movedURL = nil
            return (c, u)
        }
        guard let cont else {
            if let url { try? FileManager.default.removeItem(at: url) }
            return
        }
        if let error {
            if let url { try? FileManager.default.removeItem(at: url) }
            cont.resume(throwing: error)
        } else if let url {
            cont.resume(returning: (url, task.response))
        } else {
            cont.resume(throwing: DictationEngineError("The model download finished without a file"))
        }
    }
}

/// `URLSession` download with live progress reporting and cancellation support.
public struct URLSessionWhisperDownloader: WhisperDownloading {
    public init() {}

    public func download(_ url: URL) async throws -> URL {
        try await download(url) { _ in }
    }

    public func download(_ url: URL, progress: @escaping @Sendable (Double) -> Void) async throws -> URL {
        let delegate = WhisperProgressDelegate(onProgress: progress)
        let session = URLSession(configuration: .default, delegate: delegate, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        let task = session.downloadTask(with: url)
        return try await withTaskCancellationHandler {
            task.resume()
            let (kept, response) = try await delegate.waitForResult()
            if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
                try? FileManager.default.removeItem(at: kept)
                throw DictationEngineError("The model server answered \(http.statusCode)")
            }
            return kept
        } onCancel: {
            task.cancel()
        }
    }
}

/// The optional whisper.cpp models under `<data>/models/whisper/`: download (SHA-1 checked
/// against the whisper.cpp model list), cancel, delete, and locating the bundled or user-installed
/// `whisper-cli` binary.
@MainActor
public final class WhisperModelManager {
    public let root: URL
    private let downloader: WhisperDownloading
    private let binaryCandidates: [URL]
    public private(set) var downloading: Set<WhisperModelSize> = []
    public private(set) var downloadProgress: [WhisperModelSize: Double] = [:]
    private var downloadTasks: [WhisperModelSize: Task<DictationEngineError?, Never>] = [:]
    private var autoDownloadAttempted: Set<WhisperModelSize> = []
    public var onStateChange: (@MainActor () -> Void)?

    public init(
        root: URL, downloader: WhisperDownloading = URLSessionWhisperDownloader(), binaryCandidates: [URL]? = nil
    ) {
        self.root = root
        self.downloader = downloader
        self.binaryCandidates = binaryCandidates ?? Self.defaultBinaryCandidates(root: root)
    }

    /// Bundled helper inside `Flash.app/Contents/Helpers/whisper-cli` first, then a copy placed
    /// beside the models, then Homebrew / `/usr/local`.
    public static func defaultBinaryCandidates(root: URL) -> [URL] {
        [
            Bundle.main.bundleURL.appending(path: "Contents/Helpers/whisper-cli"),
            root.appending(path: "whisper-cli"),
            URL(fileURLWithPath: "/opt/homebrew/bin/whisper-cli"),
            URL(fileURLWithPath: "/usr/local/bin/whisper-cli"),
        ]
    }

    public func modelURL(_ size: WhisperModelSize) -> URL {
        root.appending(path: size.fileName)
    }

    public func isInstalled(_ size: WhisperModelSize) -> Bool {
        FileManager.default.fileExists(atPath: modelURL(size).path(percentEncoded: false))
    }

    public var installed: [WhisperModelSize] {
        WhisperModelSize.allCases.filter(isInstalled)
    }

    public func binaryURL() -> URL? {
        binaryCandidates.first { FileManager.default.isExecutableFile(atPath: $0.path(percentEncoded: false)) }
    }

    /// True when the resolved `whisper-cli` lives inside `Flash.app/Contents/Helpers/`.
    public var isBundledBinary: Bool {
        guard let url = binaryURL() else { return false }
        return url.path(percentEncoded: false).contains("Contents/Helpers/whisper-cli")
    }

    public func delete(_ size: WhisperModelSize) throws {
        cancelDownload(size)
        guard isInstalled(size) else { return }
        try FileManager.default.removeItem(at: modelURL(size))
        autoDownloadAttempted.remove(size)
        onStateChange?()
    }

    /// Starts a single-flight background download if missing (used by zero-touch Hybrid mode).
    public func ensureAutoDownload(_ size: WhisperModelSize) {
        guard !isInstalled(size), !downloading.contains(size), !autoDownloadAttempted.contains(size) else { return }
        autoDownloadAttempted.insert(size)
        Task { @MainActor [weak self] in
            _ = await self?.download(size)
        }
    }

    public func cancelDownload(_ size: WhisperModelSize) {
        guard let task = downloadTasks.removeValue(forKey: size) else { return }
        task.cancel()
        downloading.remove(size)
        downloadProgress.removeValue(forKey: size)
        onStateChange?()
    }

    /// Downloads, checks the SHA-1 and moves the model into place; a mismatch deletes the file.
    /// Single-flight for both manual Settings downloads and background auto-downloads so
    /// `cancelDownload(_:)` cancels either cleanly.
    public func download(_ size: WhisperModelSize) async -> DictationEngineError? {
        if let existing = downloadTasks[size] {
            return await existing.value
        }
        guard !downloading.contains(size) else { return nil }
        downloading.insert(size)
        downloadProgress[size] = 0
        onStateChange?()
        let task = Task { @MainActor [weak self] () -> DictationEngineError? in
            guard let self else { return nil }
            return await self.performDownload(size)
        }
        downloadTasks[size] = task
        return await task.value
    }

    private func performDownload(_ size: WhisperModelSize) async -> DictationEngineError? {
        defer {
            downloading.remove(size)
            downloadProgress.removeValue(forKey: size)
            downloadTasks.removeValue(forKey: size)
            onStateChange?()
        }
        guard !Task.isCancelled else {
            return DictationEngineError("The \(size.rawValue) model download was cancelled")
        }
        let temp: URL
        do {
            temp = try await downloader.download(size.downloadURL) { [weak self] fraction in
                Task { @MainActor [weak self] in
                    guard let self, self.downloading.contains(size) else { return }
                    self.downloadProgress[size] = fraction
                    self.onStateChange?()
                }
            }
        } catch is CancellationError {
            return DictationEngineError("The \(size.rawValue) model download was cancelled")
        } catch {
            return DictationEngineError("The \(size.rawValue) model could not be downloaded")
        }
        defer { try? FileManager.default.removeItem(at: temp) }
        guard !Task.isCancelled else {
            return DictationEngineError("The \(size.rawValue) model download was cancelled")
        }
        let digest = await Task.detached { Self.sha1Hex(of: temp) }.value
        guard digest == size.sha1 else {
            return DictationEngineError("The downloaded \(size.rawValue) model failed its checksum and was deleted")
        }
        do {
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            let target = modelURL(size)
            if FileManager.default.fileExists(atPath: target.path(percentEncoded: false)) {
                try FileManager.default.removeItem(at: target)
            }
            try FileManager.default.moveItem(at: temp, to: target)
        } catch {
            return DictationEngineError("The \(size.rawValue) model could not be saved")
        }
        return nil
    }

    /// Streams the file through SHA-1 in chunks, so a 547 MB model never sits in memory.
    public nonisolated static func sha1Hex(of url: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        var hasher = Insecure.SHA1()
        while let chunk = try? handle.read(upToCount: chunkBytes), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    nonisolated static let chunkBytes = 1 << 20
}

/// A WAV file of 16-bit little-endian PCM, the input `whisper-cli` reads.
public enum WAVFile {
    public static func data(pcm16: Data, sampleRate: Int, channels: Int = 1) -> Data {
        let bytesPerSample = 2
        let bitsPerByte = 8
        let riffHeaderBytes = 36
        let fmtChunkBytes: UInt32 = 16
        let pcmFormatTag: UInt16 = 1
        var out = Data()
        func append<T: FixedWidthInteger>(_ value: T) {
            withUnsafeBytes(of: value.littleEndian) { out.append(contentsOf: $0) }
        }
        out.append(contentsOf: Array("RIFF".utf8))
        append(UInt32(riffHeaderBytes + pcm16.count))
        out.append(contentsOf: Array("WAVEfmt ".utf8))
        append(fmtChunkBytes)
        append(pcmFormatTag)
        append(UInt16(channels))
        append(UInt32(sampleRate))
        append(UInt32(sampleRate * channels * bytesPerSample))
        append(UInt16(channels * bytesPerSample))
        append(UInt16(bytesPerSample * bitsPerByte))
        out.append(contentsOf: Array("data".utf8))
        append(UInt32(pcm16.count))
        out.append(pcm16)
        return out
    }
}
