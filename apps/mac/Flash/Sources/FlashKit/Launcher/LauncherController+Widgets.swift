import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Connects widget strip click/inline callbacks and `⌥⌘` modifier badge tracking once at startup.
    public func wireWidgetStripCallbacks() {
        content.widgetStrip.onActivate = { [weak self] card in
            self?.activateWidget(card: card, useSecondary: false)
        }
        content.widgetStrip.onSecondaryAction = { [weak self] card in
            self?.activateWidget(card: card, useSecondary: true)
        }
        content.widgetStrip.onWidgetEvent = { [weak self] event in
            self?.handleWidgetCardEvent(event)
        }
        panel.onModifierFlagsChanged = { [weak self] flags in
            guard let self else { return }
            let held = self.content.showsWidgetStrip && flags.contains([.option, .command])
            self.content.widgetStrip.setModifierHeld(held)
        }
    }

    /// Pulls the latest `[widgets]` snapshot from Rust core and updates the opt-in Root Search strip.
    /// When `[widgets] enabled = false` (default), the strip stays strictly unmounted (`0 px`).
    public func refreshWidgets() {
        guard let core else {
            widgetsSnapshot = nil
            content.widgetStrip.update(snapshot: nil)
            syncWidgetStripVisibility(shown: content.content)
            return
        }
        let snapshot: WidgetsSnapshotDTO? =
            if let raw = try? core.studioCommandJSON(StudioJSON.command("widgets_snapshot")) {
                StudioJSON.decode(WidgetsSnapshotDTO.self, raw)
            } else {
                StudioJSON.state(from: core)?.widgets
            }
        widgetsSnapshot = snapshot
        content.widgetStrip.update(snapshot: snapshot)
        syncWidgetStripVisibility(shown: content.content)
    }

    /// Updates `content.showsWidgetStrip` so widgets appear ONLY when opted-in AND empty Root Search
    /// is showing the Home list (strictly 0 px and 0 CPU when off, hidden, typing, or in any sub-scope).
    func syncWidgetStripVisibility(shown: PanelContent) {
        let shouldShow =
            shown == .list
            && session.scope == .root
            && session.holdsHome
            && session.queryIsEmpty
            && widgetsSnapshot?.enabled == true
            && !(widgetsSnapshot?.cards.isEmpty ?? true)
        content.showsWidgetStrip = shouldShow
        if !shouldShow {
            content.widgetStrip.setModifierHeld(false)
        }
        onWidgetVisibilityChanged?(shouldShow && isShown, widgetsSnapshot)
    }

    /// Invoked by `⌥⌘1–9` in the launcher panel; activates the matching visible widget slot.
    @discardableResult
    public func activateWidget(slot: Int) -> Bool {
        guard content.showsWidgetStrip,
            let cards = widgetsSnapshot?.cards,
            let card = cards.first(where: { Int($0.slot) == slot })
        else {
            return false
        }
        activateWidget(card: card, useSecondary: false)
        return true
    }

    /// Routes a widget card click, inline button, or shortcut through Rust `widgets_action`.
    public func activateWidget(
        card: WidgetCardDTO,
        useSecondary: Bool = false,
        explicitActionId: String? = nil,
        explicitTarget: String? = nil
    ) {
        let chosenAction =
            explicitActionId ?? (useSecondary ? (card.secondaryActionId ?? card.actionId) : card.actionId)
        let chosenTarget = explicitTarget ?? card.actionTarget
        var fields: [String: Any] = ["id": card.id]
        if !chosenAction.isEmpty {
            fields["action_id"] = chosenAction
        }
        if !chosenTarget.isEmpty {
            fields["action_target"] = chosenTarget
        }
        let cmd = StudioJSON.command("widgets_action", fields)
        guard let core,
            let raw = try? core.studioCommandJSON(cmd),
            let outcome = StudioJSON.decode(WidgetActionOutcomeDTO.self, raw)
        else {
            return
        }
        onWidgetAction?(outcome)
    }

    private func handleWidgetCardEvent(_ event: WidgetCardEvent) {
        switch event {
        case .primary(let card):
            activateWidget(card: card, useSecondary: false)
        case .inlineAction(let card, let actionId, let target):
            activateWidget(card: card, explicitActionId: actionId, explicitTarget: target)
        case .mediaSeek, .toggleWeatherUnit, .refreshWeather:
            onWidgetCardEvent?(event)
        }
    }
}
