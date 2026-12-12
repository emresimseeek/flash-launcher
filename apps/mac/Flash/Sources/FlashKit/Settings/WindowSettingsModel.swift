import AppKit
import FlashCore
import Foundation
import Observation

/// One row on the Window Management settings page (built-in or custom command).
public struct WindowCommandRow: Equatable, Identifiable, Sendable {
    public var id: String { entry.itemKey }
    public let entry: WindowCommandEntry
    public var hotkey: String?
    public var problem: String?
    public var holderNote: String?

    public var customID: Int64? {
        guard entry.isCustom, let suffix = entry.itemKey.split(separator: ":").last else { return nil }
        return Int64(suffix)
    }
}

/// One saved layout row on the Window Management settings page.
public struct WindowLayoutRow: Equatable, Identifiable, Sendable {
    public var id: Int64 { layout.id }
    public let layout: WindowLayout
    public var hotkey: String?
    public var problem: String?
    public var holderNote: String?
}

/// Draft state for the custom window command editor sheet.
public struct CustomCommandDraft: Equatable, Sendable {
    public var editingID: Int64?
    public var name: String = ""
    public var anchor: WindowAnchor = .left
    public var widthValue: String = "60"
    public var widthUnit: WindowUnit = .percent
    public var heightValue: String = "100"
    public var heightUnit: WindowUnit = .percent
    public var offsetXValue: String = "0"
    public var offsetXUnit: WindowUnit = .percent
    public var offsetYValue: String = "0"
    public var offsetYUnit: WindowUnit = .percent

    public init(editingID: Int64? = nil) {
        self.editingID = editingID
    }

    public init(entry: WindowCommandEntry, id: Int64) {
        self.editingID = id
        self.name = entry.title
        self.anchor = entry.anchor
        self.widthValue = Self.format(entry.width.value)
        self.widthUnit = entry.width.unit
        self.heightValue = Self.format(entry.height.value)
        self.heightUnit = entry.height.unit
        self.offsetXValue = Self.format(entry.offsetX.value)
        self.offsetXUnit = entry.offsetX.unit
        self.offsetYValue = Self.format(entry.offsetY.value)
        self.offsetYUnit = entry.offsetY.unit
    }

    /// Validates and builds a `WindowCommandSpec`, returning an error message if invalid.
    public func validated() -> CustomCommandDraftValidation {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= 64 else {
            return .invalid("Name must be 1 to 64 characters")
        }
        guard let w = Double(widthValue), w.isFinite, w > 0 else {
            return .invalid("Width must be a positive number")
        }
        guard let h = Double(heightValue), h.isFinite, h > 0 else {
            return .invalid("Height must be a positive number")
        }
        guard let ox = Double(offsetXValue), ox.isFinite else {
            return .invalid("Horizontal offset must be a number")
        }
        guard let oy = Double(offsetYValue), oy.isFinite else {
            return .invalid("Vertical offset must be a number")
        }
        return .valid(
            WindowCommandSpec(
                name: trimmed,
                anchor: anchor,
                width: WindowLength(value: w, unit: widthUnit),
                height: WindowLength(value: h, unit: heightUnit),
                offsetX: WindowLength(value: ox, unit: offsetXUnit),
                offsetY: WindowLength(value: oy, unit: offsetYUnit)
            )
        )
    }

    private static func format(_ v: Double) -> String {
        v.rounded() == v ? String(Int(v)) : String(v)
    }
}

/// Outcome of validating a `CustomCommandDraft`.
public enum CustomCommandDraftValidation: Sendable {
    case valid(WindowCommandSpec)
    case invalid(String)
}

/// View model for the Window Management settings page.
@MainActor
@Observable
public final class WindowSettingsModel {
    private var core: CoreClient
    @ObservationIgnored public var installedApps: @MainActor () -> [(id: String, name: String)]
    @ObservationIgnored public var hotkeyProblems: @MainActor () -> [String: CommandHotKeyProblem]
    @ObservationIgnored public var onHotkeysChanged: (@MainActor () -> Void)?
    @ObservationIgnored public var captureWindows: (@MainActor () async -> LayoutCaptureResult)?
    @ObservationIgnored public var previewPlace: (@Sendable (WindowRequest) throws(FlashError) -> WindowPlacement)?

    public var gap: Int = 0
    /// `windows.screen_gap`: margin at the screen edges (0 uses `gap`).
    public var screenGap: Int = 0
    /// `windows.respect_stage_manager`.
    public var respectStageManager = true
    public var repeatMode: String = "none"
    public var commands: [WindowCommandRow] = []
    public var layouts: [WindowLayoutRow] = []
    public var suggestedNote: String?
    public var layoutNote: String?
    public var errorText: String?

    public init(
        core: CoreClient,
        installedApps: @escaping @MainActor () -> [(id: String, name: String)] = { [] },
        hotkeyProblems: @escaping @MainActor () -> [String: CommandHotKeyProblem] = { [:] }
    ) {
        self.core = core
        self.installedApps = installedApps
        self.hotkeyProblems = hotkeyProblems
        self.previewPlace = { [weak core] req throws(FlashError) in
            guard let core else {
                throw FlashError(kind: .internal, message: "core not started", details: "")
            }
            return try core.windowPlace(req)
        }
        reload()
    }

    public func detach() {
        core = UnavailableCore()
        previewPlace = nil
    }

    public func reload() {
        gap = core.intSetting("windows.gap") ?? 0
        screenGap = core.intSetting("windows.screen_gap") ?? 0
        respectStageManager = core.boolSetting("windows.respect_stage_manager") ?? true
        repeatMode = core.stringSetting("windows.repeat") ?? "none"
        let hotkeys = Dictionary(uniqueKeysWithValues: ((try? core.hotkeys()) ?? []).map { ($0.itemKey, $0.combo) })
        let problems = hotkeyProblems()
        let apps = installedApps()

        let entries = (try? core.windowCommands()) ?? []
        commands = entries.map { entry in
            let comboText = hotkeys[entry.itemKey]
            let note = comboText.flatMap { try? Combo(parsing: $0) }
                .flatMap { KnownHotkeyHolders.note(for: $0, installed: apps)?.text }
            return WindowCommandRow(
                entry: entry,
                hotkey: comboText,
                problem: problems[entry.itemKey]?.text,
                holderNote: note
            )
        }

        let savedLayouts = (try? core.windowLayouts()) ?? []
        layouts = savedLayouts.map { layout in
            let comboText = hotkeys[layout.itemKey]
            let note = comboText.flatMap { try? Combo(parsing: $0) }
                .flatMap { KnownHotkeyHolders.note(for: $0, installed: apps)?.text }
            return WindowLayoutRow(
                layout: layout,
                hotkey: comboText,
                problem: problems[layout.itemKey]?.text,
                holderNote: note
            )
        }
    }

    public func setGap(_ value: Int) {
        let clamped = max(0, min(64, value))
        do {
            try core.setSetting("windows.gap", String(clamped))
            gap = clamped
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    public func setScreenGap(_ value: Int) {
        let clamped = max(0, min(64, value))
        do {
            try core.setSetting("windows.screen_gap", String(clamped))
            screenGap = clamped
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    public func setRespectStageManager(_ on: Bool) {
        do {
            try core.setSetting("windows.respect_stage_manager", TomlList.encodeBool(on))
            respectStageManager = on
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    public func setRepeatMode(_ value: String) {
        do {
            try core.setSetting("windows.repeat", "\"\(value)\"")
            repeatMode = value
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    public func applySuggestedHotkeys() {
        let existing = Set(((try? core.hotkeys()) ?? []).map(\.itemKey))
        let result = SuggestedWindowHotKeys.apply(
            existing: existing,
            installedApps: installedApps()
        ) { itemKey, combo in
            (try? core.setHotkey(combo, for: itemKey)) != nil
        }
        suggestedNote = result.summary
        reload()
        onHotkeysChanged?()
    }

    /// Saves a new or edited custom command; returns an error message on failure.
    @discardableResult
    public func saveCustomCommand(_ draft: CustomCommandDraft) -> String? {
        let spec: WindowCommandSpec
        switch draft.validated() {
        case .valid(let valid): spec = valid
        case .invalid(let message): return message
        }
        do {
            if let id = draft.editingID {
                try core.updateWindowCommand(id, spec)
            } else {
                _ = try core.addWindowCommand(spec)
            }
            reload()
            return nil
        } catch {
            return error.message
        }
    }

    public func removeCustomCommand(_ id: Int64) {
        do {
            try core.removeWindowCommand(id)
            reload()
            onHotkeysChanged?()
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    /// Queries the core's placement engine for a saved custom command's preview rectangle on `screen`.
    public func previewFrame(forCommandID id: Int64, on screen: WindowScreen) -> WindowRect? {
        guard let previewPlace else { return nil }
        let sample = WindowRect(
            x: screen.visible.x, y: screen.visible.y,
            width: max(1, screen.visible.width / 2), height: max(1, screen.visible.height / 2)
        )
        return try? previewPlace(
            WindowRequest(screens: [screen], window: sample, windowToken: 0, command: String(id))
        ).frame
    }

    /// Computes a live placement preview rectangle for an unsaved or edited `CustomCommandDraft`
    /// on `screen` (matching the core's custom geometry rules, ignoring `[windows] gap`).
    public static func previewFrame(for draft: CustomCommandDraft, on screen: WindowScreen) -> WindowRect? {
        guard case .valid(let spec) = draft.validated() else { return nil }
        let bounds = screen.visible
        func resolve(_ len: WindowLength, _ dim: Double) -> Double {
            switch len.unit {
            case .percent: dim * (len.value / 100.0)
            case .points: len.value * screen.scale
            }
        }
        let rawW = resolve(spec.width, bounds.width)
        let rawH = resolve(spec.height, bounds.height)
        let ox = resolve(spec.offsetX, bounds.width)
        let oy = resolve(spec.offsetY, bounds.height)
        let baseX: Double
        switch spec.anchor {
        case .topLeft, .left, .bottomLeft: baseX = bounds.x
        case .top, .center, .bottom: baseX = bounds.x + (bounds.width - rawW) / 2.0
        case .topRight, .right, .bottomRight: baseX = bounds.x + bounds.width - rawW
        }
        let baseY: Double
        switch spec.anchor {
        case .topLeft, .top, .topRight: baseY = bounds.y
        case .left, .center, .right: baseY = bounds.y + (bounds.height - rawH) / 2.0
        case .bottomLeft, .bottom, .bottomRight: baseY = bounds.y + bounds.height - rawH
        }
        let bLeft = bounds.x.rounded()
        let bTop = bounds.y.rounded()
        let bRight = (bounds.x + bounds.width).rounded()
        let bBottom = (bounds.y + bounds.height).rounded()
        let bW = max(1.0, bRight - bLeft)
        let bH = max(1.0, bBottom - bTop)
        let w = min(max(1.0, rawW.rounded()), bW)
        let h = min(max(1.0, rawH.rounded()), bH)
        let x = min(max(bLeft, (baseX + ox).rounded()), max(bLeft, bRight - w))
        let y = min(max(bTop, (baseY + oy).rounded()), max(bTop, bBottom - h))
        return WindowRect(x: x, y: y, width: w, height: h)
    }

    public func saveCurrentLayout(name: String, others: WindowLayoutOthers, replacing id: Int64 = 0) {
        guard let captureWindows else { return }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let captured = await captureWindows()
            guard !captured.screens.isEmpty else {
                self.layoutNote = "No displays available"
                return
            }
            do {
                let saved = try self.core.saveWindowLayout(
                    WindowLayoutDraft(
                        layoutID: id,
                        name: name,
                        others: others,
                        screens: captured.screens,
                        windows: captured.windows
                    )
                )
                let kept = captured.windows.count - Int(saved.dropped)
                let total = captured.totalFound
                if kept < total {
                    self.layoutNote = "Saved \(kept) of \(total) windows: a layout holds 8 per display and 32 in all"
                } else {
                    self.layoutNote = "Saved \(kept) windows"
                }
                self.reload()
                self.errorText = nil
            } catch let error as FlashError {
                self.errorText = error.message
            } catch {
                self.errorText = error.localizedDescription
            }
        }
    }

    public func renameLayout(_ id: Int64, to name: String) {
        do {
            try core.renameWindowLayout(id, name)
            reload()
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    public func removeLayout(_ id: Int64) {
        do {
            try core.removeWindowLayout(id)
            reload()
            onHotkeysChanged?()
            errorText = nil
        } catch {
            errorText = error.message
        }
    }
}
