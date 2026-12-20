import Darwin
import Foundation

/// Runs the bundled `whisper-server` on an ephemeral loopback port (`127.0.0.1` only, never LAN),
/// keeps the model warm between dictations, and terminates it after five minutes of inactivity so
/// idle memory is zero. Every failure returns `nil` so callers fall back to `whisper-cli`.
@MainActor
public final class WhisperServerManager {
    /// Idle time before the warm server is stopped and its model memory is released.
    public nonisolated static let idleTimeout: Duration = .seconds(300)
    /// Strictly local-only bind host; the server is never exposed on `0.0.0.0`.
    public nonisolated static let loopbackHost = "127.0.0.1"

    private let models: WhisperModelManager
    private let binaryCandidates: [URL]
    private let idleTimeout: Duration
    private let session: URLSession
    private var process: Process?
    private var port: UInt16?
    private var runningModel: WhisperModelSize?
    private var startingModel: WhisperModelSize?
    private var ready = false
    private var launchTask: Task<Void, Never>?
    private var idleTask: Task<Void, Never>?

    public init(
        models: WhisperModelManager,
        binaryCandidates: [URL]? = nil,
        idleTimeout: Duration = WhisperServerManager.idleTimeout,
        session: URLSession = .shared
    ) {
        self.models = models
        self.binaryCandidates = binaryCandidates ?? Self.defaultBinaryCandidates(root: models.root)
        self.idleTimeout = idleTimeout
        self.session = session
    }

    /// Bundled helper inside `Flash.app/Contents/Helpers/whisper-server` first, then a copy beside
    /// the models, then Homebrew / `/usr/local`.
    public nonisolated static func defaultBinaryCandidates(root: URL) -> [URL] {
        [
            Bundle.main.bundleURL.appending(path: "Contents/Helpers/whisper-server"),
            root.appending(path: "whisper-server"),
            URL(fileURLWithPath: "/opt/homebrew/bin/whisper-server"),
            URL(fileURLWithPath: "/usr/local/bin/whisper-server"),
        ]
    }

    public func binaryURL() -> URL? {
        binaryCandidates.first { FileManager.default.isExecutableFile(atPath: $0.path(percentEncoded: false)) }
    }

    /// Whether a warm model is currently loaded and ready.
    public var isWarm: Bool { ready && process?.isRunning == true }

    /// The model currently loaded (or starting) in the warm server, if any.
    public var warmModel: WhisperModelSize? { runningModel }

    /// Zero-based safe dynamic audio context: clips shorter than 25 s get a 64-frame-rounded
    /// window with a 1.5 s margin so speech is never truncated; longer clips omit `-ac` (full 1500).
    public nonisolated static func audioContextFrames(durationSeconds: Double) -> Int? {
        DictationMetrics.whisperAudioContextFrames(durationSeconds: durationSeconds)
    }

    /// The `whisper-server` launch arguments: loopback bind, explicit port, greedy decoding,
    /// Flash Attention, and no timestamps.
    public nonisolated static func serverArguments(
        modelURL: URL, port: UInt16, threads: Int
    ) -> [String] {
        [
            "-m", modelURL.path(percentEncoded: false),
            "--host", loopbackHost,
            "--port", String(port),
            "-t", String(max(1, threads)),
            "-bs", "1",
            "-bo", "1",
            "-fa",
            "-nt",
        ]
    }

    /// Lazily starts the warm server for `model` without blocking the caller.
    public func warmUp(model: WhisperModelSize) {
        guard binaryURL() != nil, models.isInstalled(model) else { return }
        if ready, runningModel == model, process?.isRunning == true {
            touch()
            return
        }
        if startingModel == model, launchTask != nil { return }
        stop()
        beginStart(model: model)
    }

    /// Stops the warm server when the selected model changes.
    public func modelChanged(to model: WhisperModelSize) {
        if runningModel != nil, runningModel != model {
            stop()
        }
    }

    /// Stops the warm server when the model file it holds is deleted.
    public func modelDeleted(_ model: WhisperModelSize) {
        if runningModel == model {
            stop()
        }
    }

    /// Stops the process immediately and cancels pending idle/startup work.
    public func stop() {
        idleTask?.cancel()
        idleTask = nil
        launchTask?.cancel()
        launchTask = nil
        startingModel = nil
        if let process {
            if process.isRunning {
                process.terminate()
            }
            self.process = nil
        }
        port = nil
        ready = false
        runningModel = nil
    }

    /// Transcribes 16 kHz mono 16-bit PCM through the warm server. Returns `nil` on any failure
    /// (or when the helper/model is missing) so the caller can fall back to `whisper-cli`.
    public func transcribe(
        pcm: Data, model: WhisperModelSize, language: String, prompt: String?,
        timeout: Duration = .seconds(60)
    ) async -> String? {
        guard !pcm.isEmpty, binaryURL() != nil, models.isInstalled(model) else { return nil }
        guard let port = await ensureReady(model: model) else { return nil }
        let wav = WAVFile.data(pcm16: pcm, sampleRate: Int(DictationMetrics.whisperSampleRate))
        let duration = Double(pcm.count / 2) / DictationMetrics.whisperSampleRate
        let boundary = "FlashDictationBoundary-\(UUID().uuidString)"
        var body = Data()
        func appendText(_ text: String) {
            body.append(Data(text.utf8))
        }
        func appendField(_ name: String, _ value: String) {
            appendText("--\(boundary)\r\n")
            appendText("Content-Disposition: form-data; name=\"\(name)\"\r\n\r\n")
            appendText("\(value)\r\n")
        }
        appendText("--\(boundary)\r\n")
        appendText(
            "Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n")
        appendText("Content-Type: audio/wav\r\n\r\n")
        body.append(wav)
        appendText("\r\n")
        appendField("response_format", "json")
        appendField("no_timestamps", "true")
        appendField("language", language)
        appendField("beam_size", "1")
        appendField("best_of", "1")
        appendField("temperature", "0.0")
        if let frames = Self.audioContextFrames(durationSeconds: duration) {
            appendField("audio_ctx", String(frames))
        }
        if let prompt {
            let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                appendField("prompt", trimmed)
            }
        }
        appendText("--\(boundary)--\r\n")

        guard let url = URL(string: "http://\(Self.loopbackHost):\(port)/inference") else {
            stop()
            return nil
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        request.httpBody = body
        request.timeoutInterval = max(1, Double(timeout.components.seconds))
        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
                let decoded = try? JSONDecoder().decode(InferenceResponse.self, from: data)
            else {
                stop()
                return nil
            }
            touch()
            return Self.normalizedText(decoded.text)
        } catch {
            stop()
            return nil
        }
    }

    // MARK: Startup and idle lifecycle

    private func beginStart(model: WhisperModelSize) {
        guard let binary = binaryURL(), let port = Self.loopbackPort() else { return }
        let threads = max(2, min(8, ProcessInfo.processInfo.activeProcessorCount / 2))
        let arguments = Self.serverArguments(
            modelURL: models.modelURL(model), port: port, threads: threads)
        let process = Process()
        process.executableURL = binary
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        do {
            try process.run()
        } catch {
            return
        }
        self.process = process
        self.port = port
        runningModel = model
        startingModel = model
        ready = false
        launchTask = Task { @MainActor [weak self] in
            await self?.finishStart(port: port, process: process)
        }
    }

    private func finishStart(port: UInt16, process: Process) async {
        let ok = await waitUntilReady(
            port: port, process: process, timeout: DictationMetrics.whisperServerStartupTimeout)
        guard self.process === process else { return }
        if ok, process.isRunning {
            ready = true
            startingModel = nil
            launchTask = nil
            touch()
        } else {
            stop()
        }
    }

    private func ensureReady(model: WhisperModelSize) async -> UInt16? {
        if ready, runningModel == model, let process, process.isRunning, let port {
            touch()
            return port
        }
        if process == nil || runningModel != model {
            stop()
            beginStart(model: model)
        }
        if let task = launchTask {
            await task.value
        }
        if ready, runningModel == model, let process, process.isRunning, let port {
            touch()
            return port
        }
        return nil
    }

    private func waitUntilReady(port: UInt16, process: Process, timeout: Duration) async -> Bool {
        let deadline = ContinuousClock.now.advanced(by: timeout)
        guard let url = URL(string: "http://\(Self.loopbackHost):\(port)/health") else { return false }
        while ContinuousClock.now < deadline {
            if Task.isCancelled || !process.isRunning { return false }
            var request = URLRequest(url: url)
            request.timeoutInterval = 0.5
            if let (_, response) = try? await session.data(for: request),
                (response as? HTTPURLResponse)?.statusCode == 200
            {
                return true
            }
            try? await Task.sleep(for: .milliseconds(25))
        }
        return false
    }

    private func touch() {
        idleTask?.cancel()
        let timeout = idleTimeout
        idleTask = Task { @MainActor [weak self] in
            do {
                try await Task.sleep(for: timeout)
            } catch {
                return
            }
            guard let self, !Task.isCancelled else { return }
            self.stop()
        }
    }

    /// Finds an ephemeral free port bound to loopback only.
    nonisolated static func loopbackPort() -> UInt16? {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        var address = sockaddr_in()
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = 0
        address.sin_addr = in_addr(s_addr: "127.0.0.1".withCString { inet_addr($0) })
        let bound = withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPointer in
                bind(fd, sockaddrPointer, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bound == 0 else { return nil }
        var assigned = sockaddr_in()
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        let named = withUnsafeMutablePointer(to: &assigned) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPointer in
                getsockname(fd, sockaddrPointer, &length)
            }
        }
        guard named == 0 else { return nil }
        return UInt16(bigEndian: assigned.sin_port)
    }

    private static func normalizedText(_ raw: String) -> String {
        let lines = raw.split(whereSeparator: \.isNewline).compactMap { line -> String? in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard !trimmed.isEmpty else { return nil }
            if (trimmed.hasPrefix("[") && trimmed.hasSuffix("]"))
                || (trimmed.hasPrefix("(") && trimmed.hasSuffix(")"))
            {
                return nil
            }
            return trimmed
        }
        return lines.joined(separator: " ")
    }
}

private struct InferenceResponse: Decodable {
    let text: String
}
