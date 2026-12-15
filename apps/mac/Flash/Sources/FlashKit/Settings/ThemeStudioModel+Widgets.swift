import FlashCore
import Foundation

extension ThemeStudioModel {
    // MARK: - Root Search Widgets Mutations

    func applyWidgetsSnapshot(_ snap: WidgetsSnapshotDTO) {
        widgetsSnapshot = snap
        widgetsEnabled = snap.enabled
        widgetsCompact = snap.compact
        widgetsShowShortcuts = snap.showShortcuts
        widgetsLayout = snap.layout
        widgetsShortcutDisplay = snap.shortcutDisplay
        widgetsRowCount = snap.rowCount
        widgetOrder = snap.order
        widgetPluginSlots = snap.pluginSlots
        widgetSizes = snap.sizes
        widgetConfig = snap.config
        widgetCards = snap.cards
    }

    public func setWidgetsEnabled(_ enabled: Bool) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command("widgets_set_enabled", ["enabled": enabled]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func setWidgetsLayout(_ layout: String) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command("widgets_set_layout", ["layout": layout]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            } else {
                widgetsLayout = layout
                widgetsCompact = (layout == "strip")
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func setWidgetsShortcutDisplay(_ mode: String) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command("widgets_set_layout", ["shortcut_display": mode]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            } else {
                widgetsShortcutDisplay = mode
                widgetsShowShortcuts = (mode != "off")
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func setWidgetsCompact(_ compact: Bool) {
        setWidgetsLayout(compact ? "strip" : "grid")
    }

    public func setWidgetsShowShortcuts(_ show: Bool) {
        setWidgetsShortcutDisplay(show ? "on_modifier" : "off")
    }

    public func setWidgetSize(id: String, size: String) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command("widgets_set_size", ["id": id, "size": size]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            } else {
                widgetSizes[id] = size
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func resolvedWidgetSize(for id: String) -> String {
        if let explicit = widgetSizes[id], !explicit.isEmpty {
            return explicit
        }
        if let card = widgetCards.first(where: { $0.id == id }), !card.size.isEmpty {
            return card.size
        }
        if let desc = Self.allWidgetDescriptors.first(where: { $0.id == id }) {
            return desc.defaultSize
        }
        return "compact"
    }

    public func widgetConfigObject(for id: String) -> [String: WidgetJSONValue] {
        widgetConfig[id]?.objectValue ?? [:]
    }

    public func setWidgetConfig(id: String, config: [String: Any]) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command("widgets_set_config", ["id": id, "config": config]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func isWidgetEnabled(_ id: String) -> Bool {
        if id.hasPrefix("plugin:") {
            let pluginId = String(id.dropFirst("plugin:".count))
            return widgetPluginSlots.contains(pluginId)
        }
        return widgetOrder.contains(id)
    }

    public func toggleWidget(_ id: String, enabled: Bool) {
        if id.hasPrefix("plugin:") {
            let pluginId = String(id.dropFirst("plugin:".count))
            togglePluginWidget(pluginId, enabled: enabled)
            return
        }
        var next = widgetOrder
        if enabled {
            if !next.contains(id) {
                next.append(id)
            }
        } else {
            next.removeAll { $0 == id }
        }
        applyWidgetOrder(next, pluginSlots: widgetPluginSlots)
    }

    public func isPluginWidgetEnabled(_ pluginId: String) -> Bool {
        widgetPluginSlots.contains(pluginId)
    }

    public func togglePluginWidget(_ pluginId: String, enabled: Bool) {
        var nextSlots = widgetPluginSlots
        if enabled {
            if !nextSlots.contains(pluginId) {
                nextSlots.append(pluginId)
            }
        } else {
            nextSlots.removeAll { $0 == pluginId }
        }
        applyWidgetOrder(widgetOrder, pluginSlots: nextSlots)
    }

    public func moveWidget(_ id: String, up: Bool) {
        if id.hasPrefix("plugin:") {
            let pluginId = String(id.dropFirst("plugin:".count))
            guard let index = widgetPluginSlots.firstIndex(of: pluginId) else { return }
            let target = up ? index - 1 : index + 1
            guard widgetPluginSlots.indices.contains(target) else { return }
            var next = widgetPluginSlots
            next.swapAt(index, target)
            applyWidgetOrder(widgetOrder, pluginSlots: next)
            return
        }
        guard let index = widgetOrder.firstIndex(of: id) else { return }
        let target = up ? index - 1 : index + 1
        guard widgetOrder.indices.contains(target) else { return }
        var next = widgetOrder
        next.swapAt(index, target)
        applyWidgetOrder(next, pluginSlots: widgetPluginSlots)
    }

    /// Reorders `sourceId` to the position of `targetId` for native drag-and-drop reordering.
    public func reorderWidget(sourceId: String, toTargetId targetId: String) {
        guard sourceId != targetId else { return }
        if sourceId.hasPrefix("plugin:") && targetId.hasPrefix("plugin:") {
            let src = String(sourceId.dropFirst("plugin:".count))
            let dst = String(targetId.dropFirst("plugin:".count))
            guard let fromIdx = widgetPluginSlots.firstIndex(of: src),
                let toIdx = widgetPluginSlots.firstIndex(of: dst)
            else { return }
            var next = widgetPluginSlots
            let moved = next.remove(at: fromIdx)
            next.insert(moved, at: toIdx)
            applyWidgetOrder(widgetOrder, pluginSlots: next)
            return
        }
        guard let fromIdx = widgetOrder.firstIndex(of: sourceId),
            let toIdx = widgetOrder.firstIndex(of: targetId)
        else { return }
        var next = widgetOrder
        let moved = next.remove(at: fromIdx)
        next.insert(moved, at: toIdx)
        applyWidgetOrder(next, pluginSlots: widgetPluginSlots)
    }

    private func applyWidgetOrder(_ nextOrder: [String], pluginSlots nextSlots: [String]) {
        errorText = nil
        do {
            let raw = try studioCore.studioCommandJSON(
                StudioJSON.command(
                    "widgets_set_order",
                    ["order": nextOrder, "plugin_slots": nextSlots]
                ))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                applyWidgetsSnapshot(snap)
            } else {
                widgetOrder = nextOrder
                widgetPluginSlots = nextSlots
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    /// Active widget identifiers in slot order (built-in widgets followed by active plugin slots, capped at 9).
    public var activeWidgetSlotIds: [String] {
        var ids = widgetOrder
        for pluginId in widgetPluginSlots where ids.count < 9 {
            ids.append("plugin:\(pluginId)")
        }
        return Array(ids.prefix(9))
    }

    /// All built-in widget descriptors ordered with enabled widgets first (matching `widgetOrder`)
    /// followed by any disabled widgets so users can reorder or re-enable cleanly.
    public var orderedWidgetDescriptors: [WidgetOptionDescriptor] {
        let byId = Dictionary(uniqueKeysWithValues: Self.allWidgetDescriptors.map { ($0.id, $0) })
        var ordered: [WidgetOptionDescriptor] = widgetOrder.compactMap { byId[$0] }
        for desc in Self.allWidgetDescriptors where !widgetOrder.contains(desc.id) {
            ordered.append(desc)
        }
        return ordered
    }
}
