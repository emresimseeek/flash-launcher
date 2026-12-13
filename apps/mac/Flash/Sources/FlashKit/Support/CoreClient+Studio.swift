import FlashCore
import Foundation

/// Default stubs on `CoreClient` for M7 Studio (Theme Studio, Opt-In Root Search Widgets,
/// Scheduled Encrypted Backups, BYO-Folder Sync, Cloud Sync E2EE) so lightweight test fakes do not
/// have to implement the studio bridge unless they exercise it; live `Core` conforms via
/// `FlashCore/Studio.swift`.
extension CoreClient {
    public func studioStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Studio is not available on this core")
    }

    public func studioCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Studio is not available on this core")
    }
}

// MARK: - Pillar 1: Theme Studio DTOs

public struct ThemeGlassDTO: Codable, Equatable, Sendable {
    public var opacity: Double
    public var tintAlpha: Double
    public var blurStyle: String

    enum CodingKeys: String, CodingKey {
        case opacity
        case tintAlpha = "tint_alpha"
        case blurStyle = "blur_style"
    }

    public init(
        opacity: Double = CustomThemePalette.defaultGlassOpacity,
        tintAlpha: Double = CustomThemePalette.defaultGlassTintAlpha,
        blurStyle: String = CustomThemePalette.defaultBlurStyle
    ) {
        self.opacity = opacity
        self.tintAlpha = tintAlpha
        self.blurStyle = blurStyle
    }
}

public struct ThemePaletteInputDTO: Codable, Equatable, Sendable {
    public var surface: String
    public var surfaceElevated: String
    public var border: String
    public var textPrimary: String
    public var textSecondary: String
    public var accent: String
    public var statusDanger: String?
    public var statusSuccess: String?
    public var statusWarning: String?
    public var overrides: [String: String]

    enum CodingKeys: String, CodingKey {
        case surface
        case surfaceElevated = "surface_elevated"
        case border
        case textPrimary = "text_primary"
        case textSecondary = "text_secondary"
        case accent
        case statusDanger = "status_danger"
        case statusSuccess = "status_success"
        case statusWarning = "status_warning"
        case overrides
    }

    public init(
        surface: String,
        surfaceElevated: String,
        border: String,
        textPrimary: String,
        textSecondary: String,
        accent: String,
        statusDanger: String? = nil,
        statusSuccess: String? = nil,
        statusWarning: String? = nil,
        overrides: [String: String] = [:]
    ) {
        self.surface = surface
        self.surfaceElevated = surfaceElevated
        self.border = border
        self.textPrimary = textPrimary
        self.textSecondary = textSecondary
        self.accent = accent
        self.statusDanger = statusDanger
        self.statusSuccess = statusSuccess
        self.statusWarning = statusWarning
        self.overrides = overrides
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        surface = try container.decode(String.self, forKey: .surface)
        surfaceElevated = try container.decode(String.self, forKey: .surfaceElevated)
        border = try container.decode(String.self, forKey: .border)
        textPrimary = try container.decode(String.self, forKey: .textPrimary)
        textSecondary = try container.decode(String.self, forKey: .textSecondary)
        accent = try container.decode(String.self, forKey: .accent)
        statusDanger = try container.decodeIfPresent(String.self, forKey: .statusDanger)
        statusSuccess = try container.decodeIfPresent(String.self, forKey: .statusSuccess)
        statusWarning = try container.decodeIfPresent(String.self, forKey: .statusWarning)
        overrides = try container.decodeIfPresent([String: String].self, forKey: .overrides) ?? [:]
    }
}

public struct ThemeDocumentDTO: Codable, Equatable, Sendable, Identifiable {
    public var format: String
    public var version: UInt32
    public var id: String
    public var name: String
    public var author: String
    public var appearance: String
    public var glass: ThemeGlassDTO
    public var palette: ThemePaletteInputDTO

    public init(
        format: String = "flash-theme",
        version: UInt32 = 1,
        id: String,
        name: String,
        author: String = "",
        appearance: String = "dark",
        glass: ThemeGlassDTO = ThemeGlassDTO(),
        palette: ThemePaletteInputDTO
    ) {
        self.format = format
        self.version = version
        self.id = id
        self.name = name
        self.author = author
        self.appearance = appearance
        self.glass = glass
        self.palette = palette
    }
}

public struct ResolvedPaletteDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var author: String
    public var appearance: String
    public var isDark: Bool
    public var glassOpacity: Double
    public var glassTintAlpha: Double
    public var blurStyle: String
    public var roles: [String: String]
    public var rolesRgb: [String: UInt32]

    enum CodingKeys: String, CodingKey {
        case id, name, author, appearance
        case isDark = "is_dark"
        case glassOpacity = "glass_opacity"
        case glassTintAlpha = "glass_tint_alpha"
        case blurStyle = "blur_style"
        case roles
        case rolesRgb = "roles_rgb"
    }
}

public struct ThemeSummaryDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var author: String
    public var appearance: String
    public var passesAA: Bool
    public var resolved: ResolvedPaletteDTO
    public var document: ThemeDocumentDTO

    enum CodingKeys: String, CodingKey {
        case id, name, author, appearance
        case passesAA = "passes_aa"
        case resolved, document
    }
}

public struct ContrastCheckDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String { pair }
    public var pair: String
    public var foregroundRole: String
    public var backgroundRole: String
    public var ratio: Double
    public var minRatio: Double
    public var pass: Bool
    public var advisory: Bool

    enum CodingKeys: String, CodingKey {
        case pair
        case foregroundRole = "foreground_role"
        case backgroundRole = "background_role"
        case ratio
        case minRatio = "min_ratio"
        case pass, advisory
    }
}

public struct ContrastReportDTO: Codable, Equatable, Sendable {
    public var passesAA: Bool
    public var checks: [ContrastCheckDTO]

    enum CodingKeys: String, CodingKey {
        case passesAA = "passes_aa"
        case checks
    }
}

public struct ThemePreviewDTO: Codable, Equatable, Sendable {
    public var resolved: ResolvedPaletteDTO
    public var contrast: ContrastReportDTO
}

public struct ThemeSaveReplyDTO: Codable, Equatable, Sendable {
    public var theme: ThemeSummaryDTO
    public var contrast: ContrastReportDTO
}

public struct ThemeActivateReplyDTO: Codable, Equatable, Sendable {
    public var activeThemeId: String
    public var resolved: ResolvedPaletteDTO?

    enum CodingKeys: String, CodingKey {
        case activeThemeId = "active_theme_id"
        case resolved
    }
}

public struct ThemeExportDTO: Codable, Equatable, Sendable {
    public var id: String
    public var fileName: String
    public var json: String

    enum CodingKeys: String, CodingKey {
        case id
        case fileName = "file_name"
        case json
    }
}

public struct StudioThemesStateDTO: Codable, Equatable, Sendable {
    public var activeThemeId: String
    public var livePreview: Bool
    public var activeResolved: ResolvedPaletteDTO?
    public var themes: [ThemeSummaryDTO]

    enum CodingKeys: String, CodingKey {
        case activeThemeId = "active_theme_id"
        case livePreview = "live_preview"
        case activeResolved = "active_resolved"
        case themes
    }
}

// MARK: - Pillar 2: Opt-In Root Search Widgets DTOs

public struct WidgetCardDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var kind: String
    public var slot: UInt8
    public var title: String
    public var subtitle: String
    public var badge: String
    public var icon: String
    public var active: Bool
    public var actionId: String
    public var actionTarget: String
    public var secondaryActionId: String?

    enum CodingKeys: String, CodingKey {
        case id, kind, slot, title, subtitle, badge, icon, active
        case actionId = "action_id"
        case actionTarget = "action_target"
        case secondaryActionId = "secondary_action_id"
    }
}

public struct WidgetsSnapshotDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var compact: Bool
    public var showShortcuts: Bool
    public var order: [String]
    public var pluginSlots: [String]
    public var cards: [WidgetCardDTO]

    enum CodingKeys: String, CodingKey {
        case enabled, compact
        case showShortcuts = "show_shortcuts"
        case order
        case pluginSlots = "plugin_slots"
        case cards
    }
}

public struct WidgetActionOutcomeDTO: Codable, Equatable, Sendable {
    public var dispatch: String
    public var target: String
    public var arg: String

    enum CodingKeys: String, CodingKey {
        case dispatch, target, arg
    }

    public init(dispatch: String, target: String, arg: String = "") {
        self.dispatch = dispatch
        self.target = target
        self.arg = arg
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        dispatch = try container.decode(String.self, forKey: .dispatch)
        target = try container.decode(String.self, forKey: .target)
        arg = try container.decodeIfPresent(String.self, forKey: .arg) ?? ""
    }
}

// MARK: - Pillar 3 & 4: Encrypted Backups, BYO-Folder Sync & Cloud E2EE DTOs

public struct BackupMetaCountsDTO: Codable, Equatable, Sendable {
    public var snippets: Int
    public var quicklinks: Int
    public var notes: Int
    public var tasks: Int
    public var themes: Int
    public var aiCommands: Int
    public var focusCategories: Int

    enum CodingKeys: String, CodingKey {
        case snippets, quicklinks, notes, tasks, themes
        case aiCommands = "ai_commands"
        case focusCategories = "focus_categories"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        snippets = try container.decodeIfPresent(Int.self, forKey: .snippets) ?? 0
        quicklinks = try container.decodeIfPresent(Int.self, forKey: .quicklinks) ?? 0
        notes = try container.decodeIfPresent(Int.self, forKey: .notes) ?? 0
        tasks = try container.decodeIfPresent(Int.self, forKey: .tasks) ?? 0
        themes = try container.decodeIfPresent(Int.self, forKey: .themes) ?? 0
        aiCommands = try container.decodeIfPresent(Int.self, forKey: .aiCommands) ?? 0
        focusCategories = try container.decodeIfPresent(Int.self, forKey: .focusCategories) ?? 0
    }
}

public struct BackupStateDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var schedule: String
    public var directory: String
    public var resolvedDirectory: String
    public var keepLastN: Int
    public var skipOnBattery: Bool
    public var onBattery: Bool
    public var hasSavedPassphrase: Bool
    public var lastBackupMs: Int64?
    public var lastFileName: String?
    public var lastStatus: String
    public var backupCount: Int

    enum CodingKeys: String, CodingKey {
        case enabled, schedule, directory
        case resolvedDirectory = "resolved_directory"
        case keepLastN = "keep_last_n"
        case skipOnBattery = "skip_on_battery"
        case onBattery = "on_battery"
        case hasSavedPassphrase = "has_saved_passphrase"
        case lastBackupMs = "last_backup_ms"
        case lastFileName = "last_file_name"
        case lastStatus = "last_status"
        case backupCount = "backup_count"
    }
}

public struct BackupFileInfoDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String { path }
    public var fileName: String
    public var path: String
    public var sizeBytes: UInt64
    public var createdMs: Int64
    public var os: String
    public var appVersion: String
    public var counts: BackupMetaCountsDTO

    enum CodingKeys: String, CodingKey {
        case fileName = "file_name"
        case path
        case sizeBytes = "size_bytes"
        case createdMs = "created_ms"
        case os
        case appVersion = "app_version"
        case counts
    }
}

public struct BackupPreviewSummaryDTO: Codable, Equatable, Sendable {
    public var createdMs: Int64
    public var os: String
    public var isSameOs: Bool
    public var appVersion: String
    public var counts: BackupMetaCountsDTO

    enum CodingKeys: String, CodingKey {
        case createdMs = "created_ms"
        case os
        case isSameOs = "is_same_os"
        case appVersion = "app_version"
        case counts
    }
}

public struct BackupNowReplyDTO: Codable, Equatable, Sendable {
    public var ok: Bool
    public var fileName: String
    public var path: String
    public var createdMs: Int64
    public var counts: BackupMetaCountsDTO

    enum CodingKeys: String, CodingKey {
        case ok
        case fileName = "file_name"
        case path
        case createdMs = "created_ms"
        case counts
    }
}

public struct BackupListReplyDTO: Codable, Equatable, Sendable {
    public var directory: String
    public var backups: [BackupFileInfoDTO]
}

public struct BackupPreviewReplyDTO: Codable, Equatable, Sendable {
    public var preview: BackupPreviewSummaryDTO
}

public struct BackupRestoreReplyDTO: Codable, Equatable, Sendable {
    public var ok: Bool
    public var restored: BackupPreviewSummaryDTO
}

public struct ByoSyncStateDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var folder: String
    public var autoWatch: Bool
    public var watching: Bool
    public var settings: Bool
    public var snippets: Bool
    public var quicklinks: Bool
    public var notes: Bool
    public var themes: Bool
    public var aiCommands: Bool
    public var deviceId: String
    public var lastSyncMs: Int64?
    public var conflictsCount: Int

    enum CodingKeys: String, CodingKey {
        case enabled, folder
        case autoWatch = "auto_watch"
        case watching, settings, snippets, quicklinks, notes, themes
        case aiCommands = "ai_commands"
        case deviceId = "device_id"
        case lastSyncMs = "last_sync_ms"
        case conflictsCount = "conflicts_count"
    }
}

public struct ByoSyncNowReplyDTO: Codable, Equatable, Sendable {
    public var ok: Bool
    public var pushed: Int
    public var pulled: Int
    public var conflictsCreated: Int
    public var conflictsTotal: Int
    public var syncedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case ok, pushed, pulled
        case conflictsCreated = "conflicts_created"
        case conflictsTotal = "conflicts_total"
        case syncedAtMs = "synced_at_ms"
    }
}

public struct ByoConflictRecordDTO: Codable, Equatable, Sendable, Identifiable {
    public var id: String { conflictId }
    public var conflictId: String
    public var kind: String
    public var itemId: String
    public var detectedMs: Int64
    public var losingDeviceId: String
    public var losingUpdatedMs: Int64
    public var winningDeviceId: String

    enum CodingKeys: String, CodingKey {
        case conflictId = "conflict_id"
        case kind
        case itemId = "item_id"
        case detectedMs = "detected_ms"
        case losingDeviceId = "losing_device_id"
        case losingUpdatedMs = "losing_updated_ms"
        case winningDeviceId = "winning_device_id"
    }
}

public struct ByoConflictsReplyDTO: Codable, Equatable, Sendable {
    public var conflicts: [ByoConflictRecordDTO]
}

public struct CloudE2eeStateDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var hasLocalKey: Bool
    public var keyFingerprint: String
    public var syncEnabled: Bool
    public var keyMissingError: Bool

    enum CodingKeys: String, CodingKey {
        case enabled
        case hasLocalKey = "has_local_key"
        case keyFingerprint = "key_fingerprint"
        case syncEnabled = "sync_enabled"
        case keyMissingError = "key_missing_error"
    }
}

public struct CloudE2eeEnableReplyDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var keyFingerprint: String
    public var recoveryKey: String

    enum CodingKeys: String, CodingKey {
        case enabled
        case keyFingerprint = "key_fingerprint"
        case recoveryKey = "recovery_key"
    }
}

public struct CloudE2eeUnlockReplyDTO: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var hasLocalKey: Bool
    public var keyFingerprint: String

    enum CodingKeys: String, CodingKey {
        case enabled
        case hasLocalKey = "has_local_key"
        case keyFingerprint = "key_fingerprint"
    }
}

public struct CloudE2eeExportReplyDTO: Codable, Equatable, Sendable {
    public var keyFingerprint: String
    public var recoveryKey: String

    enum CodingKeys: String, CodingKey {
        case keyFingerprint = "key_fingerprint"
        case recoveryKey = "recovery_key"
    }
}

/// Complete redacted M7 Studio snapshot returned by `CoreClient.studioStateJSON()`.
public struct StudioStateSnapshotDTO: Codable, Equatable, Sendable {
    public var themes: StudioThemesStateDTO
    public var widgets: WidgetsSnapshotDTO
    public var backup: BackupStateDTO
    public var byoSync: ByoSyncStateDTO
    public var cloudE2ee: CloudE2eeStateDTO

    enum CodingKeys: String, CodingKey {
        case themes, widgets, backup
        case byoSync = "byo_sync"
        case cloudE2ee = "cloud_e2ee"
    }
}

/// Helper for encoding M7 Studio JSON commands and decoding typed replies.
public enum StudioJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        FocusJSON.command(op, fields)
    }

    public static func command<Payload: Encodable>(op: String, key: String, payload: Payload) -> String? {
        guard let payloadData = try? JSONEncoder().encode(payload),
            let payloadObject = try? JSONSerialization.jsonObject(with: payloadData)
        else {
            return nil
        }
        return command(op, [key: payloadObject])
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    public static func state(from core: CoreClient) -> StudioStateSnapshotDTO? {
        guard let raw = try? core.studioStateJSON() else { return nil }
        return decode(StudioStateSnapshotDTO.self, raw)
    }
}
