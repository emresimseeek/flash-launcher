import FlashCore
import Synchronization

/// The core's key call as the key thread sees it; a recording fake in the tests.
public protocol KeySink: AnyObject, Sendable {
    func keyTyped(_ key: KeyEvent) -> KeyDecision
}

/// The core behind `KeySink`. A failed call is no expansion: the key reached its app anyway, and
/// nothing about a key is logged.
final class CoreKeySink: KeySink {
    // Resolved once when the pipeline is made, so a key takes no lock; the pipeline goes with the
    // observer, before the core.
    private let core: CoreClient?

    init(box: CoreBox) {
        core = box.core
    }

    func keyTyped(_ key: KeyEvent) -> KeyDecision {
        (try? core?.keyTyped(key)) ?? .none
    }
}

/// One expansion the core asked for, handed off the key thread.
public struct ExpansionRequest: Sendable, Equatable {
    public var erase: Int
    public var text: String
    public var mode: ExpandMode
    /// When the key that completed the keyword was seen (CLOCK_UPTIME_RAW).
    public var seenAt: UInt64
    /// The pending token `KeyLane` handed out.
    public var token: UInt64
    /// True when `text` is an unrendered template that must be rendered off the key thread.
    public var isTemplate: Bool
    /// Optional trailing delimiter character to re-emit after expansion (`after_delimiter_keep`).
    public var trailingKey: String?
    /// True when `text` is a decimal snippet id whose `{argument}` fields must be prompted first.
    public var isArguments: Bool

    public init(
        erase: Int, text: String, mode: ExpandMode, seenAt: UInt64, token: UInt64,
        isTemplate: Bool = false, trailingKey: String? = nil, isArguments: Bool = false
    ) {
        self.erase = erase
        self.text = text
        self.mode = mode
        self.seenAt = seenAt
        self.token = token
        self.isTemplate = isTemplate
        self.trailingKey = trailingKey
        self.isArguments = isArguments
    }
}

/// What the key thread asks the main thread to look at.
public enum KeyThreadNotice: Sendable, Equatable {
    /// A foreign mouse-down: the secure-input state and the grant are checked again.
    case mouseDown
    case tapDisabledByTimeout
    case tapDisabledByUserInput
}

/// Callbacks the key pipeline emits off the key thread.
public struct KeyPipelineOutputs: Sendable {
    public var onExpand: @Sendable (ExpansionRequest) -> Void
    public var onNotice: @Sendable (KeyThreadNotice) -> Void

    public init(
        onExpand: @escaping @Sendable (ExpansionRequest) -> Void,
        onNotice: @escaping @Sendable (KeyThreadNotice) -> Void
    ) {
        self.onExpand = onExpand
        self.onNotice = onNotice
    }
}

/// Everything the key thread does with one event, in order: drop Flash's own events, send the OTHER
/// the main thread asked for, map, call the core, and hand an expansion on. It runs on one thread
/// only (the tap's, or main for the fallback monitor), which is what makes it the single caller of
/// `flash_key_typed`. Unchecked Sendable: its one mutable value is touched only on that thread.
public final class KeyPipeline: @unchecked Sendable {
    private let lane: KeyLane
    private let sink: KeySink
    private let filter: OwnEventFilter
    private let outputs: KeyPipelineOutputs
    private let clock: @Sendable () -> UInt64
    /// Starts one away from the lane's value, so the first event of a new observer always sends one
    /// OTHER first: a window left from before can never complete a keyword.
    private var lastSeenGeneration: UInt64
    private let translator: KeyTranslator

    public init(
        lane: KeyLane, sink: KeySink, filter: OwnEventFilter, clock: @escaping @Sendable () -> UInt64,
        outputs: KeyPipelineOutputs
    ) {
        self.lane = lane
        self.sink = sink
        self.filter = filter
        self.clock = clock
        self.outputs = outputs
        lastSeenGeneration = lane.otherGeneration.load(ordering: .relaxed) &+ 1
        translator = KeyTranslator(slot: lane.layout)
    }

    public func handle(_ event: ObservedEvent) {
        lane.eventsSeen.wrappingAdd(1, ordering: .relaxed)
        switch event.kind {
        case .tapDisabledByTimeout:
            outputs.onNotice(.tapDisabledByTimeout)
            return
        case .tapDisabledByUserInput:
            outputs.onNotice(.tapDisabledByUserInput)
            return
        case .keyDown, .mouseDown:
            break
        }
        let own = filter.match(event)
        if own.byTag || own.byPID {
            lane.ownDropped.wrappingAdd(1, ordering: .relaxed)
            if own.byTag { lane.ownByTag.wrappingAdd(1, ordering: .relaxed) }
            if own.byPID { lane.ownByPID.wrappingAdd(1, ordering: .relaxed) }
            return
        }
        // A foreign key or click before the injector's first post: the user kept typing or moved
        // the caret, so the keyword stays as typed.
        _ = lane.cancelPending()
        if event.kind == .mouseDown {
            lane.bumpOther(abort: true)
            outputs.onNotice(.mouseDown)
        }
        let generation = lane.otherGeneration.load(ordering: .relaxed)
        if generation != lastSeenGeneration {
            lastSeenGeneration = generation
            translator.reset()
            _ = sink.keyTyped(.other)
        }
        if event.kind == .mouseDown {
            // The bump above already sent the OTHER this click stands for.
            return
        }
        let state = lane.mapperState
        var event = event
        if event.units.count == 0, !KeyMapper.endsWordBeforeText(event: event, state: state) {
            // A key another program posted reaches the tap without a string: the layout types it.
            lane.emptyKeys.wrappingAdd(1, ordering: .relaxed)
            event.units = translator.translate(keyCode: event.keyCode, flags: event.flags)
        }
        let seen = clock()
        KeyMapper.map(event, state: state) { key in
            if case .character = key { lane.charactersSent.wrappingAdd(1, ordering: .relaxed) }
            let triggerText: String? =
                switch key {
                case .character(let ch): String(ch)
                case .enter: "\n"
                default: nil
                }
            switch sink.keyTyped(key) {
            case .none:
                break
            case .expand(let erase, let text, let mode):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(erase: erase, text: text, mode: mode, seenAt: seen, token: token))
            case .expandTemplate(let erase, let template):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(
                        erase: erase, text: template, mode: .type, seenAt: seen, token: token,
                        isTemplate: true))
            case .expandThenKey(let erase, let text, let mode):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(
                        erase: erase, text: text, mode: mode, seenAt: seen, token: token,
                        trailingKey: triggerText))
            case .expandTemplateThenKey(let erase, let template):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(
                        erase: erase, text: template, mode: .type, seenAt: seen, token: token,
                        isTemplate: true, trailingKey: triggerText))
            case .expandArguments(let erase, let snippetId):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(
                        erase: erase, text: snippetId, mode: .paste, seenAt: seen, token: token,
                        isArguments: true))
            case .expandArgumentsThenKey(let erase, let snippetId):
                let token = lane.markPending()
                outputs.onExpand(
                    ExpansionRequest(
                        erase: erase, text: snippetId, mode: .paste, seenAt: seen, token: token,
                        trailingKey: triggerText, isArguments: true))
            }
        }
    }

    /// The observer is going away: the core's window and any armed echo are reset on this thread
    /// before the tap goes, so a later observer starts clean.
    public func teardown() {
        _ = sink.keyTyped(.other)
        lastSeenGeneration = lane.otherGeneration.load(ordering: .relaxed) &+ 1
    }
}
