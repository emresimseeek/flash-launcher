import FlashCore
import Foundation

/// How one expansion ended, for the timing line and the status; counts and clocks only.
public struct ExpansionReport: Sendable, Equatable {
    public enum Refusal: String, Sendable, Equatable {
        case permission
        case secureInput = "secure"
        case quitting
        /// The clipboard could not be put back afterwards, so the keyword stays.
        case clipboard
        /// A foreign key or click came before the first post.
        case cancelled
        /// Rendering the snippet template failed.
        case render
    }

    public var mode: ExpandMode
    public var erase: Int
    public var scalars: Int
    public var seenAt: UInt64
    public var firstAt: UInt64 = 0
    public var lastAt: UInt64 = 0
    public var wasAborted = false
    public var refused: Refusal?
    /// The V key a paste used; 0 for typing.
    public var pasteKey: UInt16 = 0
    public var isTemplate = false
    public var renderUs: UInt64 = 0
    public var caretSteps = 0
}

/// What the main-thread half of a paste-mode expansion needs.
@MainActor
public protocol ExpansionPasting: AnyObject {
    /// The post grant read on main now: the key lane's copy is only as fresh as the last check, and
    /// a grant revoked since then must stop the expansion before its keyword is erased.
    func allowPost() -> Bool
    func prepareTemporaryPaste() -> Bool
    @discardableResult
    func paste(_ text: String, restore: Bool) -> PasteOutcome
    @discardableResult
    func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome
    /// The key ⌘V uses in the current layout.
    func pasteKeyCode() -> UInt16
}

extension ExpansionPasting {
    @discardableResult
    public func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome {
        let outcome = paste(text, restore: restore)
        if outcome == .started { afterPost?() }
        return outcome
    }
}

/// Scheduling and reporting hooks for `ExpansionPerformer`.
public struct ExpansionDispatch: Sendable {
    public var enqueue: @Sendable (@escaping @Sendable () -> Void) -> Void
    public var renderEnqueue: @Sendable (@escaping @Sendable () -> Void) -> Void
    public var onMain: @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void
    public var pasting: @MainActor @Sendable () -> ExpansionPasting?
    /// Gathers OS facts on main (including watcher check-now and capture callback wait) and invokes
    /// `done` with the render request.
    public var prepareTemplateFacts:
        @MainActor @Sendable (@escaping @MainActor @Sendable (SnippetRenderRequest) -> Void) -> Void
    /// Renders a snippet template on the render queue.
    public var renderTemplate:
        @Sendable (_ template: String, _ request: SnippetRenderRequest) -> Result<RenderedSnippet, FlashError>
    /// Prompts the user for `{argument}` values on main; calls `done` with the rendered snippet or nil on cancel.
    public var promptArguments:
        (
            @MainActor @Sendable (
                _ request: ExpansionRequest,
                _ done: @escaping @MainActor @Sendable (RenderedSnippet?) -> Void
            ) -> Void
        )?
    public var report: @Sendable (ExpansionReport) -> Void

    public init(
        enqueue: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void = ExpansionPerformer.injectQueue,
        renderEnqueue: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void = ExpansionPerformer
            .renderQueueEnqueue,
        onMain: @escaping @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void = { work in
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        },
        pasting: @escaping @MainActor @Sendable () -> ExpansionPasting?,
        prepareTemplateFacts:
            @escaping @MainActor @Sendable (@escaping @MainActor @Sendable (SnippetRenderRequest) -> Void) -> Void = {
                done in done(SnippetRenderRequest())
            },
        renderTemplate:
            @escaping @Sendable (_ template: String, _ request: SnippetRenderRequest) -> Result<
                RenderedSnippet, FlashError
            > = {
                _, _ in .failure(FlashError(kind: .invalidArgument, message: "template renderer unavailable"))
            },
        promptArguments:
            (
                @MainActor @Sendable (
                    _ request: ExpansionRequest,
                    _ done: @escaping @MainActor @Sendable (RenderedSnippet?) -> Void
                ) -> Void
            )? = nil,
        report: @escaping @Sendable (ExpansionReport) -> Void
    ) {
        self.enqueue = enqueue
        self.renderEnqueue = renderEnqueue
        self.onMain = onMain
        self.pasting = pasting
        self.prepareTemplateFacts = prepareTemplateFacts
        self.renderTemplate = renderTemplate
        self.promptArguments = promptArguments
        self.report = report
    }
}

/// Performs the expansions the key thread hands over, off the key thread, so the tap's callback
/// returns at once and is never disabled for being slow. Typing runs on the serial `flash.inject`
/// queue; a paste runs as one asynchronous block on main, so the queue never waits for main and a
/// quit that drains the queue never waits on itself. Expansions run one at a time, in order.
public final class ExpansionPerformer: Sendable {
    /// Longer texts always paste: a 65 536-scalar typing run would post 131 072 events.
    public static let typeScalarCap = 2000

    private let lane: KeyLane
    private let injector: KeyInjector
    private let suppression = SuppressionInterval()
    private let dispatch: ExpansionDispatch

    public init(lane: KeyLane, injector: KeyInjector, dispatch: ExpansionDispatch) {
        self.lane = lane
        self.injector = injector
        self.dispatch = dispatch
    }

    static let queue = DispatchQueue(label: "flash.inject", qos: .userInteractive)
    static let renderQueue = DispatchQueue(label: "flash.render", qos: .userInteractive)

    public static let injectQueue: @Sendable (@escaping @Sendable () -> Void) -> Void = { work in
        queue.async(execute: work)
    }

    public static let renderQueueEnqueue: @Sendable (@escaping @Sendable () -> Void) -> Void = { work in
        renderQueue.async(execute: work)
    }

    /// Waits for the jobs queued so far, at most `timeout`; for quit, after `quitting` is set so
    /// unstarted jobs drop themselves.
    public static func drain(timeout: DispatchTime) {
        queue.drain(timeout: timeout)
    }

    /// Waits for in-flight template renders, at most `timeout`; called at quit before `drain`.
    public static func drainRender(timeout: DispatchTime) {
        renderQueue.drain(timeout: timeout)
    }

    /// The mode the app uses: the core's answer, except that a very long text always pastes.
    public static func mode(for request: ExpansionRequest) -> ExpandMode {
        request.text.unicodeScalars.count > typeScalarCap ? .paste : request.mode
    }

    /// Called on the key thread.
    public func submit(_ request: ExpansionRequest) {
        if request.isArguments {
            submitArguments(request)
            return
        }
        if request.isTemplate {
            submitTemplate(request)
            return
        }
        let mode = Self.mode(for: request)
        dispatch.enqueue { [self] in run(request, mode: mode, caretSteps: 0, renderUs: 0) }
    }

    private func submitArguments(_ request: ExpansionRequest) {
        let dispatch = self.dispatch
        let lane = self.lane
        dispatch.onMain { [self] in
            guard !lane.isQuitting.load(ordering: .relaxed), let prompt = dispatch.promptArguments else {
                finishTemplateRefusal(request, refusal: .cancelled, renderUs: 0)
                return
            }
            prompt(request) { [self] rendered in
                guard let rendered else {
                    finishTemplateRefusal(request, refusal: .cancelled, renderUs: 0)
                    return
                }
                let steps = KeyInjector.caretStepCount(in: rendered.text, from: rendered.cursorAt)
                let resolvedMode: ExpandMode =
                    rendered.text.unicodeScalars.count > Self.typeScalarCap ? .paste : rendered.mode
                let freshToken = lane.markPending()
                let postRequest = ExpansionRequest(
                    erase: request.erase,
                    text: rendered.text,
                    mode: resolvedMode,
                    seenAt: request.seenAt,
                    token: freshToken,
                    isTemplate: true,
                    trailingKey: request.trailingKey
                )
                dispatch.enqueue { [self] in
                    run(postRequest, mode: resolvedMode, caretSteps: steps, renderUs: 0)
                }
            }
        }
    }

    private func submitTemplate(_ request: ExpansionRequest) {
        let dispatch = self.dispatch
        let lane = self.lane
        dispatch.onMain { [self] in
            if lane.isQuitting.load(ordering: .relaxed) {
                finishTemplateRefusal(request, refusal: .quitting, renderUs: 0)
                return
            }
            dispatch.prepareTemplateFacts { [self] renderReq in
                if lane.isQuitting.load(ordering: .relaxed) {
                    finishTemplateRefusal(request, refusal: .quitting, renderUs: 0)
                    return
                }
                dispatch.renderEnqueue { [self] in
                    runTemplateRender(request, renderRequest: renderReq)
                }
            }
        }
    }

    private func runTemplateRender(_ request: ExpansionRequest, renderRequest: SnippetRenderRequest) {
        if lane.isQuitting.load(ordering: .relaxed) {
            finishTemplateRefusal(request, refusal: .quitting, renderUs: 0)
            return
        }
        let started = injector.now()
        let result = dispatch.renderTemplate(request.text, renderRequest)
        let elapsedUs = (injector.now() &- started) / 1_000
        switch result {
        case .failure:
            finishTemplateRefusal(request, refusal: .render, renderUs: elapsedUs)
        case .success(let rendered):
            let steps = KeyInjector.caretStepCount(in: rendered.text, from: rendered.cursorAt)
            let resolvedMode: ExpandMode =
                rendered.text.unicodeScalars.count > Self.typeScalarCap ? .paste : rendered.mode
            let postRequest = ExpansionRequest(
                erase: request.erase,
                text: rendered.text,
                mode: resolvedMode,
                seenAt: request.seenAt,
                token: request.token,
                isTemplate: true,
                trailingKey: request.trailingKey
            )
            dispatch.enqueue { [self] in
                run(postRequest, mode: resolvedMode, caretSteps: steps, renderUs: elapsedUs)
            }
        }
    }

    private func finishTemplateRefusal(
        _ request: ExpansionRequest, refusal: ExpansionReport.Refusal, renderUs: UInt64
    ) {
        _ = lane.claim(request.token)
        lane.bumpOther()
        var outcome = ExpansionReport(
            mode: .type, erase: request.erase, scalars: 0, seenAt: request.seenAt)
        outcome.isTemplate = true
        outcome.renderUs = renderUs
        outcome.refused = refusal
        dispatch.report(outcome)
    }

    private func refusal() -> ExpansionReport.Refusal? {
        if lane.isQuitting.load(ordering: .relaxed) { return .quitting }
        if !lane.canPostNow.load(ordering: .relaxed) || !lane.canListenNow.load(ordering: .relaxed) {
            return .permission
        }
        // Posted keys would land in a password field.
        if lane.isSecureInputOn.load(ordering: .relaxed) { return .secureInput }
        return nil
    }

    private func run(
        _ request: ExpansionRequest, mode: ExpandMode, caretSteps: Int, renderUs: UInt64
    ) {
        var outcome = ExpansionReport(
            mode: mode, erase: request.erase, scalars: request.text.unicodeScalars.count,
            seenAt: request.seenAt)
        outcome.isTemplate = request.isTemplate
        outcome.renderUs = renderUs
        outcome.caretSteps = caretSteps
        if let refused = refusal() {
            _ = lane.claim(request.token)
            if request.isTemplate { lane.bumpOther() }
            outcome.refused = refused
            dispatch.report(outcome)
            return
        }
        lane.ownDropped.store(0, ordering: .relaxed)
        lane.ownByTag.store(0, ordering: .relaxed)
        lane.ownByPID.store(0, ordering: .relaxed)
        injector.waitForModifiers()
        switch mode {
        case .type:
            runType(request, outcome: outcome, caretSteps: caretSteps)
        case .paste:
            runPaste(request, outcome: outcome, caretSteps: caretSteps)
        }
    }

    private func runType(_ request: ExpansionRequest, outcome: ExpansionReport, caretSteps: Int) {
        var outcome = outcome
        guard lane.claim(request.token) else {
            if request.isTemplate { lane.bumpOther() }
            outcome.refused = .cancelled
            dispatch.report(outcome)
            return
        }
        let abortFrom = lane.abortGeneration.load(ordering: .relaxed)
        injector.setSuppression(suppression.seconds(for: .type))
        outcome.firstAt = injector.now()
        injector.erase(request.erase)
        let typed = injector.type(request.text, abortFrom: abortFrom)
        var effectiveCaretSteps = caretSteps
        if !typed.aborted, let tail = request.trailingKey, !tail.isEmpty {
            _ = injector.type(tail, abortFrom: abortFrom)
            if effectiveCaretSteps > 0 {
                effectiveCaretSteps += tail.unicodeScalars.count
            }
        }
        if !typed.aborted && effectiveCaretSteps > 0 {
            injector.stepCaretLeft(effectiveCaretSteps)
        }
        outcome.lastAt = injector.now()
        outcome.wasAborted = typed.aborted
        suppression.record(outcome.lastAt - outcome.firstAt, for: .type)
        lane.bumpOther()
        dispatch.report(outcome)
    }

    private func runPaste(_ request: ExpansionRequest, outcome: ExpansionReport, caretSteps: Int) {
        var outcome = outcome
        let lane = self.lane
        let injector = self.injector
        let suppression = self.suppression
        let dispatch = self.dispatch
        dispatch.onMain {
            let refuse: (ExpansionReport.Refusal) -> Void = { reason in
                if request.isTemplate { lane.bumpOther() }
                outcome.refused = reason
                dispatch.report(outcome)
            }
            guard !lane.isQuitting.load(ordering: .relaxed) else {
                if request.isTemplate { refuse(.quitting) }
                return
            }
            guard lane.claim(request.token) else {
                refuse(.cancelled)
                return
            }
            guard let paster = dispatch.pasting() else {
                refuse(.clipboard)
                return
            }
            guard paster.allowPost() else {
                refuse(.permission)
                return
            }
            guard paster.prepareTemporaryPaste() else {
                // Nothing was erased: the user's clipboard is never wiped by an expansion.
                refuse(.clipboard)
                return
            }
            injector.setSuppression(suppression.seconds(for: .paste))
            outcome.firstAt = injector.now()
            injector.erase(request.erase)
            outcome.pasteKey = paster.pasteKeyCode()
            let tail = request.trailingKey
            if request.isTemplate || tail != nil {
                let firstAt = outcome.firstAt
                let baseOutcome = outcome
                let abortFrom = lane.abortGeneration.load(ordering: .relaxed)
                let pasteOutcome = paster.paste(request.text, restore: true) {
                    var effectiveSteps = caretSteps
                    if let tail, !tail.isEmpty {
                        _ = injector.type(tail, abortFrom: abortFrom)
                        if effectiveSteps > 0 {
                            effectiveSteps += tail.unicodeScalars.count
                        }
                    }
                    if effectiveSteps > 0 {
                        injector.stepCaretLeft(effectiveSteps)
                    }
                    var doneOutcome = baseOutcome
                    doneOutcome.lastAt = injector.now()
                    suppression.record(doneOutcome.lastAt - firstAt, for: .paste)
                    lane.bumpOther()
                    dispatch.report(doneOutcome)
                }
                if pasteOutcome != .started {
                    refuse(.permission)
                }
            } else {
                paster.paste(request.text, restore: true)
                outcome.lastAt = injector.now()
                suppression.record(outcome.lastAt - outcome.firstAt, for: .paste)
                lane.bumpOther()
                dispatch.report(outcome)
            }
        }
    }
}
