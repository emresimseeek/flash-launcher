import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// Visual category grouping in the Settings > Widgets gallery.
public enum WidgetCategory: String, CaseIterable, Equatable, Sendable {
    case essentials = "Essentials"
    case liveInfo = "Live Info"
    case utilities = "Utilities"
}

/// Built-in opt-in Root Search widget metadata displayed in Settings > Widgets.
public struct WidgetOptionDescriptor: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let subtitle: String
    public let symbol: String
    public let category: WidgetCategory
    public let defaultSize: String
    public let isConfigurable: Bool

    public init(
        id: String,
        title: String,
        subtitle: String,
        symbol: String,
        category: WidgetCategory = .essentials,
        defaultSize: String = "medium",
        isConfigurable: Bool = false
    ) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.symbol = symbol
        self.category = category
        self.defaultSize = defaultSize
        self.isConfigurable = isConfigurable
    }
}

/// View model for Settings > Theme Studio (custom `.flashtheme` authoring, WCAG 2.1 AA contrast,
/// live multi-window preview, 1-click export/import, and opt-in Root Search Widgets configuration).
@MainActor
@Observable
public final class ThemeStudioModel {
    public static let allWidgetDescriptors: [WidgetOptionDescriptor] = [
        WidgetOptionDescriptor(
            id: "now_playing",
            title: "Now Playing",
            subtitle: "Live album art, playback controls & progress scrubber",
            symbol: "music.note",
            category: .essentials,
            defaultSize: "medium"
        ),
        WidgetOptionDescriptor(
            id: "next_event",
            title: "Up Next",
            subtitle: "Meeting countdown, 1-click Join & second event preview",
            symbol: "calendar",
            category: .essentials,
            defaultSize: "medium"
        ),
        WidgetOptionDescriptor(
            id: "pinned_notes",
            title: "Notes & Tasks",
            subtitle: "Pinned note excerpt, checkable tasks & quick capture",
            symbol: "note.text",
            category: .essentials,
            defaultSize: "medium",
            isConfigurable: true
        ),
        WidgetOptionDescriptor(
            id: "weather",
            title: "Weather",
            subtitle: "Opt-in Open-Meteo current temp, Hi/Lo & hourly strip",
            symbol: "cloud.sun.fill",
            category: .liveInfo,
            defaultSize: "medium",
            isConfigurable: true
        ),
        WidgetOptionDescriptor(
            id: "system_monitor",
            title: "System Monitor",
            subtitle: "CPU sparkline, RAM & Battery/SSD micro-ring gauges",
            symbol: "cpu",
            category: .liveInfo,
            defaultSize: "medium",
            isConfigurable: true
        ),
        WidgetOptionDescriptor(
            id: "world_clock",
            title: "World Clock",
            subtitle: "Multi-city tabular clocks & working-hours indicator dots",
            symbol: "globe",
            category: .liveInfo,
            defaultSize: "medium",
            isConfigurable: true
        ),
        WidgetOptionDescriptor(
            id: "focus_timer",
            title: "Focus Timer",
            subtitle: "1-click Pomodoro presets & live ticking pause/extend",
            symbol: "timer",
            category: .utilities,
            defaultSize: "compact",
            isConfigurable: true
        ),
        WidgetOptionDescriptor(
            id: "clipboard_quick",
            title: "Recent Clipboard",
            subtitle: "Latest non-sensitive clip with 1-click Copy",
            symbol: "doc.on.clipboard",
            category: .utilities,
            defaultSize: "compact"
        ),
        WidgetOptionDescriptor(
            id: "ai_sessions",
            title: "Flash AI",
            subtitle: "Resume latest chat or start a new session in one click",
            symbol: "sparkles",
            category: .utilities,
            defaultSize: "compact"
        ),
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

    @ObservationIgnored var studioCore: CoreClient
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
    public internal(set) var widgetsSnapshot: WidgetsSnapshotDTO?
    public internal(set) var widgetsEnabled: Bool = false
    public internal(set) var widgetsCompact: Bool = true
    public internal(set) var widgetsShowShortcuts: Bool = true
    public internal(set) var widgetsLayout: String = "strip"
    public internal(set) var widgetsShortcutDisplay: String = "on_modifier"
    public internal(set) var widgetsRowCount: UInt8 = 0
    public internal(set) var widgetOrder: [String] = [
        "next_event", "now_playing", "pinned_notes", "ai_sessions",
    ]
    public internal(set) var widgetPluginSlots: [String] = []
    public internal(set) var widgetSizes: [String: String] = [:]
    public internal(set) var widgetConfig: WidgetJSONValue = .object([:])
    public internal(set) var widgetCards: [WidgetCardDTO] = []
    public internal(set) var installedPlugins: [InstalledPlugin] = []
    public var focusedConfigWidgetId: String?
    @ObservationIgnored private var hasLoaded = false

    public init(core: CoreClient, deferLoad: Bool = false) {
        self.studioCore = core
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
        studioCore = UnavailableCore()
    }

    /// Reads the latest M7 Studio state snapshot (`themes` + `widgets`) from Rust core.
    public func reload() {
        hasLoaded = true
        installedPlugins = (try? studioCore.plugins()) ?? []
        guard let snap = StudioJSON.state(from: studioCore) else { return }
        themes = snap.themes.themes
        activeThemeId = snap.themes.activeThemeId
        livePreviewEnabled = snap.themes.livePreview
        CustomThemeStore.shared.applyActive(snap.themes.activeResolved)

        applyWidgetsSnapshot(snap.widgets)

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
            try studioCore.setSetting("theme_studio.live_preview", enabled ? "true" : "false")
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
            let raw = try studioCore.studioCommandJSON(cmd)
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
            let raw = try studioCore.studioCommandJSON(cmd)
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
            let raw = try studioCore.studioCommandJSON(StudioJSON.command("theme_activate", ["id": id]))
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
            _ = try studioCore.studioCommandJSON(StudioJSON.command("theme_delete", ["id": id]))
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
            let raw = try studioCore.studioCommandJSON(StudioJSON.command("theme_export", ["id": id]))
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
            let raw = try studioCore.studioCommandJSON(StudioJSON.command("theme_import", ["json": trimmed]))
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

}
