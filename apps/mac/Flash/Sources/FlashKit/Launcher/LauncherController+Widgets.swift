import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Connects widget strip click callbacks once during startup.
    public func wireWidgetStripCallbacks() {
        content.widgetStrip.onActivate = { [weak self] card in
            self?.activateWidget(card: card, useSecondary: false)
        }
        content.widgetStrip.onSecondaryAction = { [weak self] card in
            self?.activateWidget(card: card, useSecondary: true)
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
    /// is showing the Home list (strictly 0 px when off, typing, or in any sub-scope).
    func syncWidgetStripVisibility(shown: PanelContent) {
        let shouldShow =
            shown == .list
            && session.scope == .root
            && session.holdsHome
            && session.queryIsEmpty
            && widgetsSnapshot?.enabled == true
            && !(widgetsSnapshot?.cards.isEmpty ?? true)
        content.showsWidgetStrip = shouldShow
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

    /// Routes a widget card click or shortcut through Rust `widgets_action` and dispatches the outcome.
    public func activateWidget(card: WidgetCardDTO, useSecondary: Bool = false) {
        let chosenAction = useSecondary ? (card.secondaryActionId ?? card.actionId) : card.actionId
        var fields: [String: Any] = ["id": card.id]
        if !chosenAction.isEmpty {
            fields["action_id"] = chosenAction
        }
        if !card.actionTarget.isEmpty {
            fields["action_target"] = card.actionTarget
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
}
