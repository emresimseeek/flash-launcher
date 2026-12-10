import FlashCore
import Foundation

/// How Selected Text was invoked.
public enum SelectionOrigin: Equatable, Sendable {
    /// Global hotkey while the panel was hidden.
    case hotkey
    /// Command row inside the open launcher panel.
    case panel
}

/// What the text scope shows when opened.
public struct TextScopeState: Equatable, Sendable {
    public var source: TextSource
    public var fallbackHeader: String?
    public var emptyMessage: String?

    public init(source: TextSource, fallbackHeader: String? = nil, emptyMessage: String? = nil) {
        self.source = source
        self.fallbackHeader = fallbackHeader
        self.emptyMessage = emptyMessage
    }

    public var headerTitle: String {
        switch source {
        case .selection: return "Selected Text"
        case .clipboardHistory: return "Text from Clipboard History"
        }
    }
}

/// Core text-input seam for `SelectionEntry`; faked in unit tests.
public protocol TextInputStore: Sendable {
    func setTextInput(_ text: String, source: TextSource, flags: TextInputFlags) throws(FlashError)
    func clearTextInput() throws(FlashError)
}

extension Core: TextInputStore {}

/// Coordinates invoking Selected Text from a hotkey or the panel, enforcing the read ceiling,
/// single-read concurrency, off-main clipboard-history fallback, and miss messages.
@MainActor
public final class SelectionEntry {
    /// Maximum wall time from hotkey/Enter to opening the text scope so a hung app never makes the
    /// hotkey feel dead.
    public static let readCeiling: Duration = .milliseconds(500)
    /// Fixed fallback header when the input came from clipboard history (the app never holds the
    /// clip's text).
    public static let clipboardFallbackHeader = "Use Clipboard Text with…"

    private let reader: SelectionReading
    private let store: TextInputStore
    private let scheduler: Scheduler
    private let queue: DispatchQueue
    private let turkishPreferred: () -> Bool
    private let probe: TimingProbe?

    public var copyFallbackEnabled = false
    public var onOpenScope: (@MainActor (TextScopeState, FrontApp?) -> Void)?
    public var onUpdateEmptyMessage: (@MainActor (String) -> Void)?
    public var onNoAccess: (@MainActor () -> Void)?
    public var onFallbackHeader: (@MainActor (String) -> String)?

    private var isReading = false
    private var token: UInt64 = 0
    private let tokenBox = AtomicToken()
    /// True while a text-scope session (selection or clipboard history) owns the core text input;
    /// cleared on `cancel()` so a stale off-main history load only clears core when no newer
    /// session owns it.
    private var hasLiveSession = false
    public private(set) var droppedReads = 0
    private var lastCopyMetrics = CopyProbeMetrics()

    private final class AtomicToken: @unchecked Sendable {
        private let lock = NSLock()
        private var value: UInt64 = 0
        func set(_ newValue: UInt64) {
            lock.withLock { value = newValue }
        }
        func get() -> UInt64 {
            lock.withLock { value }
        }
    }

    public init(
        reader: SelectionReading,
        store: TextInputStore,
        scheduler: Scheduler,
        queue: DispatchQueue = DispatchQueue(label: "flash.selection.history", qos: .userInitiated),
        turkishPreferred: @escaping () -> Bool = { prefersTurkishCase() },
        probe: TimingProbe? = nil
    ) {
        self.reader = reader
        self.store = store
        self.scheduler = scheduler
        self.queue = queue
        self.turkishPreferred = turkishPreferred
        self.probe = probe
    }

    public func recordCopyMetrics(_ metrics: CopyProbeMetrics) {
        lastCopyMetrics = metrics
    }

    /// Cancels any in-flight read or off-main history load (called when the user opens another
    /// scope, presses the plain launcher hotkey, or hides the panel).
    public func cancel() {
        token &+= 1
        tokenBox.set(token)
        hasLiveSession = false
        isReading = false
    }

    /// Starts one selection read for `front` and opens the text scope when it completes or hits
    /// `readCeiling`.
    public func openSelectedText(front: FrontApp?, origin _: SelectionOrigin) {
        guard !isReading else {
            droppedReads += 1
            return
        }
        guard let front else {
            openMiss(.unavailable, route: "none", readMs: 0, front: nil)
            return
        }
        token &+= 1
        let myToken = token
        tokenBox.set(myToken)
        hasLiveSession = false
        isReading = true
        lastCopyMetrics = CopyProbeMetrics()
        let started = uptimeNanoseconds()
        var settled = false

        let ceilingWork = scheduler.schedule(after: Self.readCeiling) { [weak self] in
            guard let self, !settled, self.token == myToken else { return }
            settled = true
            self.isReading = false
            let ms = Int((uptimeNanoseconds() - started) / 1_000_000)
            let miss: SelectionMiss = self.lastCopyMetrics.posted ? .copyTimeout : .notAnswering
            let route = self.lastCopyMetrics.posted ? "copy" : "ax"
            self.openMiss(miss, route: route, readMs: ms, front: front)
        }

        reader.read(front: front, allowCopy: copyFallbackEnabled) { [weak self] result in
            guard let self else { return }
            ceilingWork.cancel()
            let ms = Int((uptimeNanoseconds() - started) / 1_000_000)
            guard !settled, self.token == myToken else { return }
            settled = true
            self.isReading = false
            self.handleRead(result, readMs: ms, front: front, myToken: myToken)
        }
    }

    private func handleRead(_ result: SelectionRead, readMs: Int, front: FrontApp, myToken: UInt64) {
        switch result {
        case .text(let text, let route, let editable):
            var flags: TextInputFlags = []
            if turkishPreferred() { flags.insert(.turkish) }
            if editable == false { flags.insert(.notEditable) }
            do {
                try store.setTextInput(text, source: .selection, flags: flags)
            } catch {
                openMiss(.tooLong, route: route.rawValue, readMs: readMs, front: front)
                return
            }
            hasLiveSession = true
            let header = onFallbackHeader?(text) ?? HomeLayout.fallbackHeader(text)
            let state = TextScopeState(source: .selection, fallbackHeader: header, emptyMessage: nil)
            onOpenScope?(state, front)
            writeProbe(route: route.rawValue, result: "text", readMs: readMs, editable: editable)

        case .miss(.nothingSelected):
            openFromClipboardHistory(readMs: readMs, front: front, myToken: myToken)

        case .miss(.noAccess):
            writeProbe(route: "ax", result: SelectionMiss.noAccess.rawValue, readMs: readMs, editable: nil)
            onNoAccess?()

        case .miss(.ownApp):
            writeProbe(route: "ax", result: SelectionMiss.ownApp.rawValue, readMs: readMs, editable: nil)

        case .miss(let miss):
            let route = lastCopyMetrics.posted ? "copy" : "ax"
            openMiss(miss, route: route, readMs: readMs, front: front)
        }
    }

    private func openFromClipboardHistory(readMs: Int, front: FrontApp, myToken: UInt64) {
        hasLiveSession = true
        let state = TextScopeState(
            source: .clipboardHistory,
            fallbackHeader: Self.clipboardFallbackHeader,
            emptyMessage: nil
        )
        onOpenScope?(state, front)
        writeProbe(route: "ax", result: SelectionMiss.nothingSelected.rawValue, readMs: readMs, editable: nil)

        var flags: TextInputFlags = []
        if turkishPreferred() { flags.insert(.turkish) }
        let store = self.store
        let capturedFlags = flags
        let tokenBox = self.tokenBox
        queue.async { [weak self] in
            guard tokenBox.get() == myToken else { return }
            let outcome: Result<Void, FlashError>
            do {
                try store.setTextInput("", source: .clipboardHistory, flags: capturedFlags)
                outcome = .success(())
            } catch let error as FlashError {
                outcome = .failure(error)
            } catch {
                outcome = .failure(FlashError(kind: .internal, message: "\(error)"))
            }
            Task { @MainActor [weak self] in
                guard let self else { return }
                switch outcome {
                case .success:
                    if self.token != myToken, !self.hasLiveSession {
                        try? store.clearTextInput()
                    }
                case .failure(let err):
                    guard self.token == myToken else { return }
                    self.hasLiveSession = false
                    self.onUpdateEmptyMessage?(Self.historyErrorMessage(err.kind))
                }
            }
        }
    }

    private func openMiss(_ miss: SelectionMiss, route: String, readMs: Int, front: FrontApp?) {
        let state = TextScopeState(
            source: .selection,
            fallbackHeader: nil,
            emptyMessage: Self.missMessage(miss)
        )
        onOpenScope?(state, front)
        writeProbe(route: route, result: miss.rawValue, readMs: readMs, editable: nil)
    }

    private func writeProbe(route: String, result: String, readMs: Int, editable: Bool?) {
        guard let probe else { return }
        let editStr = editable.map { $0 ? "1" : "0" } ?? "-"
        let m = lastCopyMetrics
        let line =
            "selection route=\(route) result=\(result) read_ms=\(readMs) editable=\(editStr) post=\(m.posted ? 1 : 0) moves=\(m.moves) settle=\(m.settle) late=\(m.late ? 1 : 0) restored=\(m.restored ? 1 : 0)"
        probe.write(line)
    }

    public static func missMessage(_ miss: SelectionMiss) -> String {
        switch miss {
        case .nothingSelected:
            return "Select some text first."
        case .notAnswering:
            return "The app did not answer in time. Try again."
        case .unavailable:
            return
                "This app does not share its selection. To read it by copying, turn on Copy the selection in Settings > Clipboard."
        case .copyTimeout:
            return "Nothing was copied. Select some text, or the app may be busy."
        case .noText:
            return "The selection holds no text."
        case .secure:
            return "Flash does not read password fields."
        case .tooLong:
            return "The selection is over 1 MB."
        case .multiple:
            return "Select one piece of text."
        case .readsBlocked:
            return "macOS asks before Flash reads the clipboard, so Flash could not copy the selection."
        case .clipboardTooBig:
            return "The clipboard holds over 50 MB, so Flash did not copy the selection."
        case .noAccess, .ownApp:
            return ""
        }
    }

    public static func historyErrorMessage(_ kind: FlashErrorKind) -> String {
        switch kind {
        case .notFound:
            return "Select some text first."
        case .timeout:
            return "Clipboard History is busy. Try again."
        case .invalidArgument:
            return "The newest text in Clipboard History is over 1 MB."
        default:
            return "Select some text first."
        }
    }
}
