import FlashCore
import Foundation

/// Default stub on `CoreClient` for the M8 30-Second Full Migrator so lightweight test fakes do
/// not have to implement the migrator bridge unless they exercise it; live `Core` conforms via
/// `FlashCore/Migrator.swift`.
extension CoreClient {
    public func migratorCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "30-Second Full Migrator is not available on this core")
    }
}

// MARK: - M8 30-Second Full Migrator DTOs

/// Conflict resolution policy applied when an incoming item collides with existing Flash state.
public enum MigratorConflictPolicy: String, Codable, CaseIterable, Equatable, Sendable, Identifiable {
    case skip
    case overwrite
    case keepBoth = "keep_both"

    public var id: String { rawValue }

    /// Short display title for pickers and segmented controls.
    public var label: String {
        switch self {
        case .skip: return "Skip"
        case .overwrite: return "Overwrite"
        case .keepBoth: return "Keep Both"
        }
    }
}

/// Per-category inclusion toggles for migrator `preview` and `apply` requests.
public struct MigratorCategoryInclude: Codable, Equatable, Sendable {
    public var snippets: Bool
    public var quicklinks: Bool
    public var aliases: Bool
    public var hotkeys: Bool
    public var windowLayouts: Bool

    enum CodingKeys: String, CodingKey {
        case snippets
        case quicklinks
        case aliases
        case hotkeys
        case windowLayouts = "window_layouts"
    }

    public init(
        snippets: Bool = true,
        quicklinks: Bool = true,
        aliases: Bool = true,
        hotkeys: Bool = true,
        windowLayouts: Bool = true
    ) {
        self.snippets = snippets
        self.quicklinks = quicklinks
        self.aliases = aliases
        self.hotkeys = hotkeys
        self.windowLayouts = windowLayouts
    }

    /// Whether at least one category is enabled for import.
    public var hasAnyEnabled: Bool {
        snippets || quicklinks || aliases || hotkeys || windowLayouts
    }

    /// Encodes the include flags into a dictionary suitable for JSON command payloads.
    public var jsonDictionary: [String: Any] {
        [
            "snippets": snippets,
            "quicklinks": quicklinks,
            "aliases": aliases,
            "hotkeys": hotkeys,
            "window_layouts": windowLayouts,
        ]
    }
}

/// Metadata describing one supported migration input format from `{"op": "formats"}`.
public struct MigratorFormatInfo: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var label: String
    public var extensions: [String]
    public var supports: [String]

    public init(id: String, label: String, extensions: [String], supports: [String]) {
        self.id = id
        self.label = label
        self.extensions = extensions
        self.supports = supports
    }
}

/// Response returned by `{"op": "formats"}`.
public struct MigratorFormatsResponse: Codable, Equatable, Sendable {
    public var ok: Bool
    public var maxFileBytes: UInt64
    public var conflictPolicies: [String]
    public var categories: [String]
    public var formats: [MigratorFormatInfo]

    enum CodingKeys: String, CodingKey {
        case ok
        case maxFileBytes = "max_file_bytes"
        case conflictPolicies = "conflict_policies"
        case categories
        case formats
    }
}

/// Item counts broken down across all five migration categories.
public struct MigratorCategoryCounts: Codable, Equatable, Sendable {
    public var snippets: UInt32
    public var quicklinks: UInt32
    public var aliases: UInt32
    public var hotkeys: UInt32
    public var windowLayouts: UInt32

    enum CodingKeys: String, CodingKey {
        case snippets
        case quicklinks
        case aliases
        case hotkeys
        case windowLayouts = "window_layouts"
    }

    public init(
        snippets: UInt32 = 0,
        quicklinks: UInt32 = 0,
        aliases: UInt32 = 0,
        hotkeys: UInt32 = 0,
        windowLayouts: UInt32 = 0
    ) {
        self.snippets = snippets
        self.quicklinks = quicklinks
        self.aliases = aliases
        self.hotkeys = hotkeys
        self.windowLayouts = windowLayouts
    }

    /// Sum of counts across all five categories.
    public var total: UInt32 {
        snippets + quicklinks + aliases + hotkeys + windowLayouts
    }

    /// Non-zero category fragments formatted for concise UI summaries.
    public var summaryParts: [String] {
        var parts: [String] = []
        if snippets > 0 { parts.append(snippets == 1 ? "1 snippet" : "\(snippets) snippets") }
        if quicklinks > 0 { parts.append(quicklinks == 1 ? "1 quicklink" : "\(quicklinks) quicklinks") }
        if aliases > 0 { parts.append(aliases == 1 ? "1 alias" : "\(aliases) aliases") }
        if hotkeys > 0 { parts.append(hotkeys == 1 ? "1 hotkey" : "\(hotkeys) hotkeys") }
        if windowLayouts > 0 {
            parts.append(windowLayouts == 1 ? "1 window layout" : "\(windowLayouts) window layouts")
        }
        return parts
    }
}

/// Aggregate preview action counts across all categories.
public struct MigratorActionableCounts: Codable, Equatable, Sendable {
    public var importNew: UInt32
    public var overwrite: UInt32
    public var skip: UInt32
    public var keepBoth: UInt32
    public var invalid: UInt32

    enum CodingKeys: String, CodingKey {
        case importNew = "import_new"
        case overwrite
        case skip
        case keepBoth = "keep_both"
        case invalid
    }

    public init(
        importNew: UInt32 = 0,
        overwrite: UInt32 = 0,
        skip: UInt32 = 0,
        keepBoth: UInt32 = 0,
        invalid: UInt32 = 0
    ) {
        self.importNew = importNew
        self.overwrite = overwrite
        self.skip = skip
        self.keepBoth = keepBoth
        self.invalid = invalid
    }

    /// Total items that will be written if applied (`importNew + overwrite + keepBoth`).
    public var writableTotal: UInt32 {
        importNew + overwrite + keepBoth
    }
}

/// One conflict between an incoming item and current Flash state.
public struct MigratorConflict: Codable, Equatable, Sendable, Identifiable {
    public var kind: String
    public var key: String
    public var existing: String
    public var incoming: String
    public var resolution: String

    public var id: String { "\(kind)::\(key)::\(resolution)" }

    public init(kind: String, key: String, existing: String, incoming: String, resolution: String) {
        self.kind = kind
        self.key = key
        self.existing = existing
        self.incoming = incoming
        self.resolution = resolution
    }
}

/// One sample item shown in a dry-run migration preview.
public struct MigratorSampleItem: Codable, Equatable, Sendable, Identifiable {
    public var kind: String
    public var title: String
    public var detail: String
    public var status: String

    public var id: String { "\(kind)::\(title)::\(detail)::\(status)" }

    public init(kind: String, title: String, detail: String, status: String) {
        self.kind = kind
        self.title = title
        self.detail = detail
        self.status = status
    }
}

/// Dry-run preview report returned by `{"op": "preview", ...}`.
public struct MigratorPreview: Codable, Equatable, Sendable {
    public var ok: Bool
    public var detectedFormat: String
    public var detectedLabel: String
    public var conflictPolicy: String
    public var needsPassphrase: Bool
    public var counts: MigratorCategoryCounts
    public var actionableCounts: MigratorActionableCounts
    public var conflicts: [MigratorConflict]
    public var warnings: [String]
    public var sampleItems: [MigratorSampleItem]

    enum CodingKeys: String, CodingKey {
        case ok
        case detectedFormat = "detected_format"
        case detectedLabel = "detected_label"
        case conflictPolicy = "conflict_policy"
        case needsPassphrase = "needs_passphrase"
        case counts
        case actionableCounts = "actionable_counts"
        case conflicts
        case warnings
        case sampleItems = "sample_items"
    }
}

/// Result returned by `{"op": "apply", ...}`.
public struct MigratorApplyResult: Codable, Equatable, Sendable {
    public var ok: Bool
    public var detectedFormat: String
    public var conflictPolicy: String
    public var imported: MigratorCategoryCounts
    public var skipped: MigratorCategoryCounts
    public var overwritten: MigratorCategoryCounts
    public var warnings: [String]

    enum CodingKeys: String, CodingKey {
        case ok
        case detectedFormat = "detected_format"
        case conflictPolicy = "conflict_policy"
        case imported
        case skipped
        case overwritten
        case warnings
    }
}

/// Helper for encoding M8 migrator JSON commands and decoding typed responses.
public enum MigratorJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        FocusJSON.command(op, fields)
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    public static func formats(from core: CoreClient) -> MigratorFormatsResponse? {
        guard let raw = try? core.migratorCommandJSON(command("formats")) else { return nil }
        return decode(MigratorFormatsResponse.self, raw)
    }
}
