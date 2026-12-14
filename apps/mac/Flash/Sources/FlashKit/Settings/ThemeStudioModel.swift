import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// Built-in opt-in Root Search widget metadata displayed in Settings > Theme Studio.
public struct WidgetOptionDescriptor: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let subtitle: String
    public let symbol: String

    public init(id: String, title: String, subtitle: String, symbol: String) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.symbol = symbol
    }
}

/// View model for Settings > Theme Studio (custom `.flashtheme` authoring, WCAG 2.1 AA contrast,
/// live multi-window preview, 1-click export/import, and opt-in Root Search Widgets configuration).
@MainActor
@Observable
public final class ThemeStudioModel {
    public static let allWidgetDescriptors: [WidgetOptionDescriptor] = [
        WidgetOptionDescriptor(
            id: "next_event", title: "Next Event",
            subtitle: "Upcoming meeting countdown and 1-click join", symbol: "calendar"),
        WidgetOptionDescriptor(
            id: "now_playing", title: "Now Playing",
            subtitle: "Current track, play/pause, and next track", symbol: "music.note"),
        WidgetOptionDescriptor(
            id: "pinned_notes", title: "Pinned Notes",
            subtitle: "Quick jump to your pinned Flash Notes", symbol: "note.text"),
        WidgetOptionDescriptor(
            id: "ai_sessions", title: "AI Sessions",
            subtitle: "Resume recent local, CLI, or BYOK Flash AI chats", symbol: "sparkles"),
    ]

    public static func defaultDraft(id: String = "custom-studio", name: String = "My Custom Theme") -> ThemeDocumentDTO
    {
        ThemeDocumentDTO(
            id: id,
            name: name,
            author: "",
            appearance: "dark",
            glass: ThemeGlassDTO(),
            palette: ThemePaletteInputDTO(
                surface: "#14161D",
                surfaceElevated: "#1D212C",
                border: "#2E3446",
                textPrimary: "#F5F7FA",
                textSecondary: "#B4BDD0",
                accent: "#FF6363",
                statusDanger: "#FF5C5C",
                statusSuccess: "#4CD964",
                statusWarning: "#FFC145",
                overrides: [:]
            )
        )
    }

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var onStudioChanged: (@MainActor () -> Void)?

    public private(set) var themes: [ThemeSummaryDTO] = []
    public private(set) var activeThemeId: String = ""
    public var livePreviewEnabled: Bool = true
    public var isLivePreviewActive: Bool = false

    public var draft: ThemeDocumentDTO = ThemeStudioModel.defaultDraft()
    public private(set) var contrastReport: ContrastReportDTO?
    public private(set) var resolvedPreview: ResolvedPaletteDTO?

    public var importJSONText: String = ""
    public var showingImportSheet: Bool = false
    public var errorText: String?
    public var noticeText: String?

    // MARK: Root Search Widgets (opt-in, off by default)
    public private(set) var widgetsEnabled: Bool = false
    public private(set) var widgetsCompact: Bool = true
    public private(set) var widgetsShowShortcuts: Bool = true
    public private(set) var widgetOrder: [String] = ThemeStudioModel.allWidgetDescriptors.map(\.id)
    public private(set) var widgetCards: [WidgetCardDTO] = []
    @ObservationIgnored private var hasLoaded = false

    public init(core: CoreClient, deferLoad: Bool = false) {
        self.core = core
        if !deferLoad {
            reload()
        }
    }

    public func ensureLoaded() {
        guard !hasLoaded else { return }
        reload()
    }

    public func detach() {
        endLivePreview()
        core = UnavailableCore()
    }

    /// Reads the latest M7 Studio state snapshot (`themes` + `widgets`) from Rust core.
    public func reload() {
        hasLoaded = true
        guard let snap = StudioJSON.state(from: core) else { return }
        themes = snap.themes.themes
        activeThemeId = snap.themes.activeThemeId
        livePreviewEnabled = snap.themes.livePreview
        CustomThemeStore.shared.applyActive(snap.themes.activeResolved)

        widgetsEnabled = snap.widgets.enabled
        widgetsCompact = snap.widgets.compact
        widgetsShowShortcuts = snap.widgets.showShortcuts
        widgetOrder = snap.widgets.order
        widgetCards = snap.widgets.cards

        if let active = themes.first(where: { $0.id == activeThemeId }), !isLivePreviewActive {
            draft = active.document
        }
        evaluateDraftContrast(applyPreview: false)
    }

    // MARK: Theme Selection & Editing

    public func selectTheme(_ summary: ThemeSummaryDTO) {
        errorText = nil
        noticeText = nil
        draft = summary.document
        isLivePreviewActive = livePreviewEnabled
        evaluateDraftContrast(applyPreview: livePreviewEnabled)
    }

    public func createNewTheme() {
        errorText = nil
        noticeText = nil
        var suffix = themes.count + 1
        var slug = "custom-theme-\(suffix)"
        let existing = Set(themes.map(\.id))
        while existing.contains(slug) {
            suffix += 1
            slug = "custom-theme-\(suffix)"
        }
        draft = Self.defaultDraft(id: slug, name: "Custom Theme \(suffix)")
        isLivePreviewActive = livePreviewEnabled
        evaluateDraftContrast(applyPreview: livePreviewEnabled)
    }

    public func duplicateTheme(_ summary: ThemeSummaryDTO) {
        errorText = nil
        noticeText = nil
        let existing = Set(themes.map(\.id))
        var candidate = "\(summary.id)-copy"
        var index = 2
        while existing.contains(candidate) {
            candidate = "\(summary.id)-copy-\(index)"
            index += 1
        }
        var copy = summary.document
        copy.id = candidate
        copy.name = "\(summary.name) Copy"
        draft = copy
        isLivePreviewActive = livePreviewEnabled
        evaluateDraftContrast(applyPreview: livePreviewEnabled)
    }

    public func setLivePreviewEnabled(_ enabled: Bool) {
        livePreviewEnabled = enabled
        do {
            try core.setSetting("theme_studio.live_preview", enabled ? "true" : "false")
            errorText = nil
        } catch {
            errorText = error.message
        }
        if enabled {
            isLivePreviewActive = true
            evaluateDraftContrast(applyPreview: true)
        } else {
            endLivePreview()
        }
    }

    public func draftEdited() {
        if livePreviewEnabled {
            isLivePreviewActive = true
        }
        evaluateDraftContrast(applyPreview: livePreviewEnabled && isLivePreviewActive)
    }

    /// Evaluates the current draft through Rust `theme_preview` (31-role resolution + WCAG 2.1 AA).
    public func evaluateDraftContrast(applyPreview: Bool) {
        guard let cmd = StudioJSON.command(op: "theme_preview", key: "theme", payload: draft) else { return }
        do {
            let raw = try core.studioCommandJSON(cmd)
            if let preview = StudioJSON.decode(ThemePreviewDTO.self, raw) {
                resolvedPreview = preview.resolved
                contrastReport = preview.contrast
                errorText = nil
                if applyPreview {
                    CustomThemeStore.shared.setLivePreview(preview.resolved)
                }
            }
        } catch {
            errorText = error.message
        }
    }

    public func endLivePreview() {
        isLivePreviewActive = false
        CustomThemeStore.shared.clearLivePreview()
    }

    @discardableResult
    public func saveDraft(activate: Bool = false) -> ThemeSummaryDTO? {
        errorText = nil
        noticeText = nil
        guard let cmd = StudioJSON.command(op: "theme_save", key: "theme", payload: draft) else {
            errorText = "Could not encode theme document"
            return nil
        }
        do {
            let raw = try core.studioCommandJSON(cmd)
            guard let reply = StudioJSON.decode(ThemeSaveReplyDTO.self, raw) else {
                errorText = "Unexpected theme save response"
                return nil
            }
            contrastReport = reply.contrast
            resolvedPreview = reply.theme.resolved
            endLivePreview()
            if activate {
                _ = activateTheme(id: reply.theme.id)
                noticeText = "Saved and activated \u{201C}\(reply.theme.name)\u{201D}"
            } else {
                reload()
                noticeText = "Saved \u{201C}\(reply.theme.name)\u{201D}"
            }
            onStudioChanged?()
            return reply.theme
        } catch {
            errorText = error.message
            return nil
        }
    }

    @discardableResult
    public func activateTheme(id: String) -> Bool {
        errorText = nil
        noticeText = nil
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("theme_activate", ["id": id]))
            if let reply = StudioJSON.decode(ThemeActivateReplyDTO.self, raw) {
                endLivePreview()
                activeThemeId = reply.activeThemeId
                CustomThemeStore.shared.applyActive(reply.resolved)
                reload()
                if id.isEmpty {
                    noticeText = "Restored built-in Flash theme"
                } else if let name = reply.resolved?.name {
                    noticeText = "Activated \u{201C}\(name)\u{201D}"
                }
                onStudioChanged?()
                return true
            }
            return false
        } catch {
            errorText = error.message
            return false
        }
    }

    public func deactivateCustomTheme() {
        _ = activateTheme(id: "")
    }

    @discardableResult
    public func deleteTheme(id: String) -> Bool {
        errorText = nil
        noticeText = nil
        do {
            _ = try core.studioCommandJSON(StudioJSON.command("theme_delete", ["id": id]))
            if activeThemeId == id {
                CustomThemeStore.shared.applyActive(nil)
            }
            endLivePreview()
            reload()
            noticeText = "Deleted theme \u{201C}\(id)\u{201D}"
            onStudioChanged?()
            return true
        } catch {
            errorText = error.message
            return false
        }
    }

    // MARK: Export / Import `.flashtheme`

    public func exportTheme(id: String) -> ThemeExportDTO? {
        errorText = nil
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("theme_export", ["id": id]))
            return StudioJSON.decode(ThemeExportDTO.self, raw)
        } catch {
            errorText = error.message
            return nil
        }
    }

    public func saveExportToFile(id: String) {
        guard let exported = exportTheme(id: id) else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = exported.fileName
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let url = panel.url {
            do {
                try exported.json.write(to: url, atomically: true, encoding: .utf8)
                noticeText = "Exported \(exported.fileName)"
            } catch {
                errorText = "Could not write theme file: \(error.localizedDescription)"
            }
        }
    }

    public func copyExportJSON(id: String) {
        guard let exported = exportTheme(id: id) else { return }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(exported.json, forType: .string)
        noticeText = "Copied \(exported.fileName) JSON to clipboard"
    }

    @discardableResult
    public func importTheme(json: String) -> ThemeSummaryDTO? {
        errorText = nil
        noticeText = nil
        let trimmed = json.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorText = "Paste a .flashtheme JSON document first"
            return nil
        }
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("theme_import", ["json": trimmed]))
            guard let reply = StudioJSON.decode(ThemeSaveReplyDTO.self, raw) else {
                errorText = "Unexpected theme import response"
                return nil
            }
            draft = reply.theme.document
            contrastReport = reply.contrast
            resolvedPreview = reply.theme.resolved
            importJSONText = ""
            showingImportSheet = false
            reload()
            noticeText = "Imported \u{201C}\(reply.theme.name)\u{201D}"
            onStudioChanged?()
            return reply.theme
        } catch {
            errorText = error.message
            return nil
        }
    }

    public func pickImportFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [UTType.json, UTType.plainText, UTType(filenameExtension: "flashtheme") ?? .json]
        if panel.runModal() == .OK, let url = panel.url {
            do {
                let text = try String(contentsOf: url, encoding: .utf8)
                _ = importTheme(json: text)
            } catch {
                errorText = "Could not read theme file: \(error.localizedDescription)"
            }
        }
    }

    // MARK: Opt-In Root Search Widgets

    public func setWidgetsEnabled(_ enabled: Bool) {
        errorText = nil
        do {
            let raw = try core.studioCommandJSON(
                StudioJSON.command("widgets_set_enabled", ["enabled": enabled]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                widgetsEnabled = snap.enabled
                widgetsCompact = snap.compact
                widgetsShowShortcuts = snap.showShortcuts
                widgetOrder = snap.order
                widgetCards = snap.cards
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func setWidgetsCompact(_ compact: Bool) {
        errorText = nil
        do {
            try core.setSetting("widgets.compact", compact ? "true" : "false")
            widgetsCompact = compact
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func setWidgetsShowShortcuts(_ show: Bool) {
        errorText = nil
        do {
            try core.setSetting("widgets.show_shortcuts", show ? "true" : "false")
            widgetsShowShortcuts = show
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
    }

    public func isWidgetEnabled(_ id: String) -> Bool {
        widgetOrder.contains(id)
    }

    public func toggleWidget(_ id: String, enabled: Bool) {
        var next = widgetOrder
        if enabled {
            if !next.contains(id) {
                next.append(id)
            }
        } else {
            next.removeAll { $0 == id }
        }
        applyWidgetOrder(next)
    }

    public func moveWidget(_ id: String, up: Bool) {
        guard let index = widgetOrder.firstIndex(of: id) else { return }
        let target = up ? index - 1 : index + 1
        guard widgetOrder.indices.contains(target) else { return }
        var next = widgetOrder
        next.swapAt(index, target)
        applyWidgetOrder(next)
    }

    private func applyWidgetOrder(_ next: [String]) {
        errorText = nil
        do {
            let raw = try core.studioCommandJSON(
                StudioJSON.command("widgets_set_order", ["order": next]))
            if let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw) {
                widgetOrder = snap.order
                widgetCards = snap.cards
            } else {
                widgetOrder = next
            }
            onStudioChanged?()
        } catch {
            errorText = error.message
        }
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
