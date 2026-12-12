import CryptoKit
import Foundation

/// Fetches a model file; faked in tests so they never touch the network.
public protocol WhisperDownloading: Sendable {
    /// Downloads `url` to a temporary file and returns its location.
    func download(_ url: URL) async throws -> URL
}

/// `URLSession` download, used only when the user presses Download in Settings.
public struct URLSessionWhisperDownloader: WhisperDownloading {
    public init() {}

    public func download(_ url: URL) async throws -> URL {
        let (location, response) = try await URLSession.shared.download(from: url)
        if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw DictationEngineError("The model server answered \(http.statusCode)")
        }
        // The session deletes its file when this returns, so it moves somewhere that stays.
        let kept = FileManager.default.temporaryDirectory.appending(path: "flash-whisper-\(UUID().uuidString).bin")
        try FileManager.default.moveItem(at: location, to: kept)
        return kept
    }
}

/// The optional whisper.cpp models under `<data>/models/whisper/`: download (user-started, SHA-1
/// checked against the whisper.cpp model list), delete, and where the `whisper-cli` binary is.
/// Dictation itself never touches the network.
@MainActor
public final class WhisperModelManager {
    public let root: URL
    private let downloader: WhisperDownloading
    private let binaryCandidates: [URL]
    public private(set) var downloading: Set<WhisperModelSize> = []

    public init(
        root: URL, downloader: WhisperDownloading = URLSessionWhisperDownloader(), binaryCandidates: [URL]? = nil
    ) {
        self.root = root
        self.downloader = downloader
        self.binaryCandidates = binaryCandidates ?? Self.defaultBinaryCandidates(root: root)
    }

    /// `/opt/homebrew` (Apple Silicon Homebrew, Metal build), `/usr/local`, then a copy the user
    /// placed next to the models.
    public static func defaultBinaryCandidates(root: URL) -> [URL] {
        [
            URL(fileURLWithPath: "/opt/homebrew/bin/whisper-cli"),
            URL(fileURLWithPath: "/usr/local/bin/whisper-cli"),
            root.appending(path: "whisper-cli"),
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

    public func delete(_ size: WhisperModelSize) throws {
        guard isInstalled(size) else { return }
        try FileManager.default.removeItem(at: modelURL(size))
    }

    /// Downloads, checks the SHA-1 and moves the model into place; a mismatch deletes the file.
    public func download(_ size: WhisperModelSize) async -> DictationEngineError? {
        guard !downloading.contains(size) else { return nil }
        downloading.insert(size)
        defer { downloading.remove(size) }
        let temp: URL
        do {
            temp = try await downloader.download(size.downloadURL)
        } catch {
            return DictationEngineError("The \(size.rawValue) model could not be downloaded")
        }
        defer { try? FileManager.default.removeItem(at: temp) }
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

    /// Streams the file through SHA-1 in chunks, so a 466 MB model never sits in memory.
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
