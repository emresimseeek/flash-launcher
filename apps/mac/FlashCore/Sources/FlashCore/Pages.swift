import CFlash
import Foundation

/// Layout kind of a plugin result block.
public enum LayoutKind: UInt32, Sendable, Equatable {
    case list = 0
    case grid = 1
    case agenda = 2
    case dashboard = 3
}

/// Responsive launcher window preset requested by a plugin manifest or reply.
public enum WindowPreset: UInt32, Sendable, Equatable {
    case `default` = 0
    case studio = 1
    case browser = 2
}

/// Summary of a block's layout returned by `Core.blockLayout`.
public struct BlockLayoutInfo: Sendable, Equatable {
    public let kind: LayoutKind
    public let columns: UInt32
    public let aspectW: UInt32
    public let aspectH: UInt32
    public let fitFill: Bool
    public let splitView: Bool
    public let hasMore: Bool
    public let hasFilter: Bool
    public let hasEmptyView: Bool
    public let dynamicPage: Bool
    public let cellSwatch: Bool
    public let cellGlyph: Bool
    public let windowPreset: WindowPreset
    public let filterTabs: Bool
    public let multilineInput: Bool

    public init(
        kind: LayoutKind = .list, columns: UInt32 = 0, aspectW: UInt32 = 0, aspectH: UInt32 = 0,
        fitFill: Bool = false, splitView: Bool = false, hasMore: Bool = false,
        hasFilter: Bool = false, hasEmptyView: Bool = false, dynamicPage: Bool = false,
        cellSwatch: Bool = false, cellGlyph: Bool = false, windowPreset: WindowPreset = .default,
        filterTabs: Bool = false, multilineInput: Bool = false
    ) {
        self.kind = kind
        self.columns = columns
        self.aspectW = aspectW
        self.aspectH = aspectH
        self.fitFill = fitFill
        self.splitView = splitView
        self.hasMore = hasMore
        self.hasFilter = hasFilter
        self.hasEmptyView = hasEmptyView
        self.dynamicPage = dynamicPage
        self.cellSwatch = cellSwatch
        self.cellGlyph = cellGlyph
        self.windowPreset = windowPreset
        self.filterTabs = filterTabs
        self.multilineInput = multilineInput
    }
}

/// Kind of one record in a block layout list.
public enum LayoutRecordKind: UInt32, Sendable, Equatable {
    case section = 1
    case item = 2
    case filterOption = 3
    case emptyState = 4
    case badge = 5
    case rowIcon = 6
    case paginationCursor = 7
    case filterPlaceholder = 8
    case hero = 9
    case metric = 10
    case sparkline = 11
    case gauge = 12
    case rangeBar = 13
    case compass = 14
    case arcGauge = 15
    case strip = 16
    case contrast = 17
    case imagePreview = 18
    case placement = 19
    case backdrop = 20
    case progress = 21
    case timeline = 22
    case countdown = 23
    case documentPage = 24
    case rowHierarchy = 25
}

/// One record from `Core.blockLayout`.
public struct LayoutRecord: Sendable, Equatable {
    public let kind: LayoutRecordKind
    public let flags: UInt32
    public let row: UInt32
    public let count: UInt32
    public let text: String
    public let imageRef: String

    public var isAllDay: Bool { (flags & UInt32(FLASH_LAYOUT_ITEM_ALL_DAY)) != 0 }
    public var isNow: Bool { (flags & UInt32(FLASH_LAYOUT_ITEM_NOW)) != 0 }
    public var isPast: Bool { (flags & UInt32(FLASH_LAYOUT_ITEM_PAST)) != 0 }
    public var isLightInk: Bool { (flags & UInt32(FLASH_LAYOUT_ITEM_LIGHT_INK)) != 0 }
    public var progressPermille: UInt32? {
        guard kind == .metric, count > 0 else { return nil }
        return min(count - 1, 1000)
    }
    public var sparklineValues: [UInt16] {
        guard kind == .sparkline, !text.isEmpty else { return [] }
        return text.split(separator: ",").compactMap { UInt16($0) }
    }

    public init(
        kind: LayoutRecordKind, flags: UInt32, row: UInt32, count: UInt32, text: String,
        imageRef: String
    ) {
        self.kind = kind
        self.flags = flags
        self.row = row
        self.count = count
        self.text = text
        self.imageRef = imageRef
    }
}

/// Resolution state of `Core.pluginImageOpen`.
public enum ImageOpenState: UInt32, Sendable, Equatable {
    case ready = 0
    case loading = 1
    case refused = 2
}

/// Sniffed image format returned by `Core.pluginImageOpen`.
public enum PluginImageType: UInt32, Sendable, Equatable {
    case none = 0
    case png = 1
    case gif = 2
    case jpeg = 3
}

/// Outcome of `Core.pluginImageOpen`.
public struct ImageOpenResult: Sendable, Equatable {
    public let state: ImageOpenState
    public let imageType: PluginImageType
    public let sizeBytes: UInt32
    public let path: String

    public init(state: ImageOpenState, imageType: PluginImageType, sizeBytes: UInt32, path: String) {
        self.state = state
        self.imageType = imageType
        self.sizeBytes = sizeBytes
        self.path = path
    }
}

/// Kind of a pushed plugin page.
public enum PageKind: UInt32, Sendable, Equatable {
    case list = 1
    case detail = 2
    case reading = 3
    case form = 4
}

/// Metadata about a pushed page returned by `Core.pageGet`.
public struct PageInfo: Sendable, Equatable {
    public let kind: PageKind
    public let pageNo: UInt32
    public let depth: UInt32
    public let filter: Bool
    public let keepMs: UInt32

    public init(kind: PageKind, pageNo: UInt32, depth: UInt32, filter: Bool, keepMs: UInt32) {
        self.kind = kind
        self.pageNo = pageNo
        self.depth = depth
        self.filter = filter
        self.keepMs = keepMs
    }
}

/// Block kind of a compiled document run.
public enum DocBlockKind: UInt16, Sendable, Equatable {
    case title = 1
    case meta = 2
    case paragraph = 3
    case heading = 4
    case quote = 5
    case listItem = 6
    case code = 7
    case rule = 8
    case tableRow = 9
    case image = 10
    case attachment = 11
}

/// Style bitmask for `DocRun`.
public struct DocStyle: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    public static let strong = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_STRONG))
    public static let emphasis = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_EMPHASIS))
    public static let underline = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_UNDERLINE))
    public static let strike = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_STRIKE))
    public static let code = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_CODE))
    public static let link = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_LINK))
    public static let image = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_IMAGE))
    public static let cell = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_CELL))
    public static let headerCell = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_HEADER_CELL))
    public static let metaLabel = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_META_LABEL))
    public static let lineBreak = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_LINE_BREAK))
    public static let ordered = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_ORDERED))
    public static let taskOpen = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_TASK_OPEN))
    public static let taskDone = DocStyle(rawValue: UInt32(FLASH_DOC_STYLE_TASK_DONE))
}

/// One compiled document run from `Core.pageGet` or `Core.pluginHelp`.
public struct DocRun: Sendable, Equatable {
    public let block: DocBlockKind
    public let level: UInt16
    public let blockNo: UInt32
    public let style: DocStyle
    public let number: UInt32
    public let text: String
    public let target: String

    public init(
        block: DocBlockKind, level: UInt16, blockNo: UInt32, style: DocStyle, number: UInt32,
        text: String, target: String
    ) {
        self.block = block
        self.level = level
        self.blockNo = blockNo
        self.style = style
        self.number = number
        self.text = text
        self.target = target
    }
}

/// Kind of one record in a `PAGE_FORM` list.
public enum FormRecordKind: UInt32, Sendable, Equatable {
    case title = 1
    case submit = 2
    case field = 3
    case option = 4
}

/// Kind of one form field.
public enum FormFieldKind: UInt32, Sendable, Equatable {
    case text = 1
    case textArea = 2
    case number = 3
    case toggle = 4
    case choice = 5
    case tags = 6
    case date = 7
    case recipients = 8
    case attachments = 9
    case description = 10
    case password = 11
    case filePicker = 12
}

/// One record from a `PAGE_FORM` list block.
public struct FormRecord: Sendable, Equatable {
    public let kind: FormRecordKind
    public let fieldKind: FormFieldKind?
    public let flags: UInt32
    public let fieldNo: UInt32
    public let limit: UInt32
    public let id: String
    public let title: String
    public let value: String
    public let hint: String

    public var isRequired: Bool { (flags & UInt32(FLASH_FIELD_FLAG_REQUIRED)) != 0 }
    public var withTime: Bool { (flags & UInt32(FLASH_FIELD_FLAG_WITH_TIME)) != 0 }
    public var supportsSuggest: Bool { (flags & UInt32(FLASH_FIELD_FLAG_SUGGEST)) != 0 }
    public var isDefaultOn: Bool { (flags & UInt32(FLASH_FIELD_FLAG_DEFAULT_ON)) != 0 }
    public var allowMultiple: Bool { (flags & UInt32(FLASH_FIELD_FLAG_ALLOW_MULTIPLE)) != 0 }
    public var canChooseDirectories: Bool { (flags & UInt32(FLASH_FIELD_FLAG_CHOOSE_DIRS)) != 0 }
    public var canChooseFiles: Bool { (flags & UInt32(FLASH_FIELD_FLAG_CHOOSE_FILES)) != 0 }

    public init(
        kind: FormRecordKind, fieldKind: FormFieldKind?, flags: UInt32, fieldNo: UInt32,
        limit: UInt32, id: String, title: String, value: String, hint: String
    ) {
        self.kind = kind
        self.fieldKind = fieldKind
        self.flags = flags
        self.fieldNo = fieldNo
        self.limit = limit
        self.id = id
        self.title = title
        self.value = value
        self.hint = hint
    }
}

/// Kind of one record in a `PAGE_STATE` list.
public enum PageStateKind: UInt32, Sendable, Equatable {
    case error = 1
    case suggestion = 2
    case submitting = 3
}

/// One record from `Core.pageState`.
public struct PageStateRecord: Sendable, Equatable {
    public static let noField: UInt32 = UInt32(FLASH_PAGE_STATE_NO_FIELD)

    public let kind: PageStateKind
    public let fieldNo: UInt32
    public let text: String
    public let value: String

    public init(kind: PageStateKind, fieldNo: UInt32, text: String, value: String) {
        self.kind = kind
        self.fieldNo = fieldNo
        self.text = text
        self.value = value
    }
}

/// Compiled payload returned by `Core.pageGet`.
public enum PagePayload: Sendable, Equatable {
    case document([DocRun])
    case form([FormRecord])
}

extension Core {
    /// Reads layout metadata and optional layout records for `(queryNo, blockNo)`.
    public func blockLayout(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> (
        BlockLayoutInfo, [LayoutRecord]
    ) {
        var raw = FlashBlockLayout()
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        try check {
            flash_block_layout(
                handle, queryNo, blockNo, &raw, UInt32(MemoryLayout<FlashBlockLayout>.size),
                &listPtr, $0)
        }
        let windowPreset: WindowPreset =
            if (raw.flags & UInt32(FLASH_LAYOUT_FLAG_WINDOW_BROWSER)) != 0 {
                .browser
            } else if (raw.flags & UInt32(FLASH_LAYOUT_FLAG_WINDOW_STUDIO)) != 0 {
                .studio
            } else {
                .default
            }
        let info = BlockLayoutInfo(
            kind: LayoutKind(rawValue: raw.kind) ?? .list,
            columns: raw.columns,
            aspectW: raw.aspect_w,
            aspectH: raw.aspect_h,
            fitFill: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_FIT_FILL)) != 0,
            splitView: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_SPLIT_VIEW)) != 0,
            hasMore: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_HAS_MORE)) != 0,
            hasFilter: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_HAS_FILTER)) != 0,
            hasEmptyView: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_HAS_EMPTY_VIEW)) != 0,
            dynamicPage: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_DYNAMIC_PAGE)) != 0,
            cellSwatch: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_CELL_SWATCH)) != 0,
            cellGlyph: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_CELL_GLYPH)) != 0,
            windowPreset: windowPreset,
            filterTabs: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_FILTER_TABS)) != 0,
            multilineInput: (raw.flags & UInt32(FLASH_LAYOUT_FLAG_MULTILINE_INPUT)) != 0
        )
        guard let listPtr else { return (info, []) }
        let records = try ListBlock.read(
            listPtr, kind: FLASH_LIST_KIND_BLOCK_LAYOUT.rawValue,
            minimumRecordSize: MemoryLayout<FlashLayoutRecord>.size
        ) { (list) throws(FlashError) in
            var out: [LayoutRecord] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let r = list.record(i, as: FlashLayoutRecord.self)
                guard let kind = LayoutRecordKind(rawValue: r.kind) else { continue }
                out.append(
                    LayoutRecord(
                        kind: kind,
                        flags: r.flags,
                        row: r.row,
                        count: r.count,
                        text: try list.text(r.text),
                        imageRef: try list.text(r.image_ref)
                    ))
            }
            return out
        }
        return (info, records)
    }

    /// Resolves and verifies an image reference for `plugin`. Call off the main thread.
    public func pluginImageOpen(plugin: String, imageRef: String) throws(FlashError) -> ImageOpenResult {
        var raw = FlashImageInfo()
        var pathStr = FlashStr(ptr: nil, len: 0)
        var plugin = plugin
        var imageRef = imageRef
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try imageRef.withTypedUTF8 { (r) throws(FlashError) in
                try check {
                    flash_plugin_image_open(
                        handle, p.baseAddress, p.count, r.baseAddress, r.count, &raw,
                        UInt32(MemoryLayout<FlashImageInfo>.size), &pathStr, $0)
                }
            }
        }
        defer { flash_string_free(pathStr) }
        return ImageOpenResult(
            state: ImageOpenState(rawValue: raw.state) ?? .refused,
            imageType: PluginImageType(rawValue: raw.image_type) ?? .none,
            sizeBytes: raw.size_bytes,
            path: string(pathStr)
        )
    }

    /// Reads metadata and compiled content (`document` or `form`) for `(plugin, pageNo)`.
    public func pageGet(plugin: String, pageNo: UInt32) throws(FlashError) -> (PageInfo, PagePayload) {
        var raw = FlashPageInfo()
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check {
                flash_page_get(
                    handle, p.baseAddress, p.count, pageNo, &raw, UInt32(MemoryLayout<FlashPageInfo>.size),
                    &listPtr, $0)
            }
        }
        let kind = PageKind(rawValue: raw.kind) ?? .detail
        let info = PageInfo(
            kind: kind,
            pageNo: raw.page_no,
            depth: raw.depth,
            filter: (raw.flags & UInt32(FLASH_PAGE_FLAG_FILTER)) != 0,
            keepMs: raw.keep_ms
        )
        guard let listPtr else {
            return (info, kind == .form ? .form([]) : .document([]))
        }
        if kind == .form {
            let records = try ListBlock.read(
                listPtr, kind: FLASH_LIST_KIND_PAGE_FORM.rawValue,
                minimumRecordSize: MemoryLayout<FlashFormRecord>.size
            ) { (list) throws(FlashError) in
                var out: [FormRecord] = []
                out.reserveCapacity(list.count)
                for i in 0..<list.count {
                    let r = list.record(i, as: FlashFormRecord.self)
                    out.append(
                        FormRecord(
                            kind: FormRecordKind(rawValue: r.kind) ?? .field,
                            fieldKind: FormFieldKind(rawValue: r.field_kind),
                            flags: r.flags,
                            fieldNo: r.field_no,
                            limit: r.limit,
                            id: try list.text(r.id),
                            title: try list.text(r.title),
                            value: try list.text(r.value),
                            hint: try list.text(r.hint)
                        ))
                }
                return out
            }
            return (info, .form(records))
        }
        let runs = try Self.readDocList(listPtr)
        return (info, .document(runs))
    }

    /// Lists page-level actions for `(plugin, pageNo)`.
    public func pageActions(plugin: String, pageNo: UInt32) throws(FlashError) -> [RowAction] {
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check { flash_page_actions(handle, p.baseAddress, p.count, pageNo, &listPtr, $0) }
        }
        guard let listPtr else { return [] }
        return try Self.decodeRowActions(listPtr)
    }

    /// Activates page action `pick` on `(plugin, pageNo)`.
    public func pageActivate(plugin: String, pageNo: UInt32, pick: UInt32) throws(FlashError) -> FlashAction {
        var raw = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check { flash_page_activate(handle, p.baseAddress, p.count, pageNo, pick, &raw, $0) }
        }
        return try FlashAction(taking: raw)
    }

    /// Closes `pageNo` and every page above it (0 closes all), returning the new top page number.
    @discardableResult
    public func pageClose(plugin: String, pageNo: UInt32) throws(FlashError) -> UInt32 {
        var top: UInt32 = 0
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check { flash_page_close(handle, p.baseAddress, p.count, pageNo, &top, $0) }
        }
        return top
    }

    /// Reads and compiles `<plugin folder>/help.md`. Call off the main thread.
    public func pluginHelp(plugin: String) throws(FlashError) -> [DocRun] {
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check { flash_plugin_help(handle, p.baseAddress, p.count, &listPtr, $0) }
        }
        guard let listPtr else { return [] }
        return try Self.readDocList(listPtr)
    }

    /// Reads the current `PAGE_STATE` records for `(plugin, pageNo)`.
    public func pageState(plugin: String, pageNo: UInt32) throws(FlashError) -> [PageStateRecord] {
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try check { flash_page_state(handle, p.baseAddress, p.count, pageNo, &listPtr, $0) }
        }
        guard let listPtr else { return [] }
        return try ListBlock.read(
            listPtr, kind: FLASH_LIST_KIND_PAGE_STATE.rawValue,
            minimumRecordSize: MemoryLayout<FlashPageStateRecord>.size
        ) { (list) throws(FlashError) in
            var out: [PageStateRecord] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let r = list.record(i, as: FlashPageStateRecord.self)
                out.append(
                    PageStateRecord(
                        kind: PageStateKind(rawValue: r.kind) ?? .error,
                        fieldNo: r.field_no,
                        text: try list.text(r.text),
                        value: try list.text(r.value)
                    ))
            }
            return out
        }
    }

    /// Validates and submits a form page's values (`[fieldId: wireValue]`).
    public func formSubmit(plugin: String, pageNo: UInt32, values: [String: String]) throws(FlashError) {
        let pairs = values.sorted { $0.key < $1.key }
        var bytes: [UInt8] = []
        var ranges: [(Range<Int>, Range<Int>)] = []
        ranges.reserveCapacity(pairs.count)
        for (k, v) in pairs {
            let ks = bytes.count
            bytes.append(contentsOf: k.utf8)
            let ke = bytes.count
            let vs = bytes.count
            bytes.append(contentsOf: v.utf8)
            let ve = bytes.count
            ranges.append((ks..<ke, vs..<ve))
        }
        var plugin = plugin
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try bytes.withUnsafeBufferPointer { (buf) throws(FlashError) in
                let base = buf.baseAddress
                let rawValues = ranges.map { kr, vr in
                    FlashFormValue(
                        field: FlashStr(ptr: base?.advanced(by: kr.lowerBound), len: kr.count),
                        value: FlashStr(ptr: base?.advanced(by: vr.lowerBound), len: vr.count)
                    )
                }
                try rawValues.withUnsafeBufferPointer { (vbuf) throws(FlashError) in
                    try check {
                        flash_form_submit(
                            handle, p.baseAddress, p.count, pageNo, vbuf.baseAddress, vbuf.count, $0)
                    }
                }
            }
        }
    }

    /// Requests live recipient suggestions for `(plugin, pageNo, fieldNo, text)`.
    public func formSuggest(plugin: String, pageNo: UInt32, fieldNo: UInt32, text: String) throws(FlashError) {
        var plugin = plugin
        var text = text
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try text.withTypedUTF8 { (t) throws(FlashError) in
                try check {
                    flash_form_suggest(handle, p.baseAddress, p.count, pageNo, fieldNo, t.baseAddress, t.count, $0)
                }
            }
        }
    }

    /// Reads the compiled split-view detail document for `row` of `(queryNo, blockNo)`.
    public func pluginRowDetail(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [DocRun] {
        var listPtr: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_plugin_row_detail(handle, queryNo, blockNo, row, &listPtr, $0) }
        guard let listPtr else { return [] }
        return try Self.readDocList(listPtr)
    }

    /// Activates plugin row action `actionIndex` (0-based, up to 20 actions) on `(queryNo, blockNo, row)`.
    public func activatePluginAction(
        queryNo: UInt64, blockNo: UInt64, row: UInt32, actionIndex: UInt32
    ) throws(FlashError) -> FlashAction {
        var raw = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try check {
            flash_activate_plugin_action(handle, queryNo, blockNo, row, actionIndex, &raw, $0)
        }
        return try FlashAction(taking: raw)
    }

    /// Test hook: feeds a JSON reply line into an installed plugin without spawning a process.
    public func testPluginFeed(plugin: String, kind: String, json: String) throws(FlashError) {
        var plugin = plugin
        var kind = kind
        var json = json
        try plugin.withTypedUTF8 { (p) throws(FlashError) in
            try kind.withTypedUTF8 { (k) throws(FlashError) in
                try json.withTypedUTF8 { (j) throws(FlashError) in
                    try check {
                        flash_test_plugin_feed(
                            handle, p.baseAddress, p.count, k.baseAddress, k.count, j.baseAddress, j.count, $0)
                    }
                }
            }
        }
    }

    private static func readDocList(_ listPtr: UnsafeMutablePointer<FlashListHeader>) throws(FlashError) -> [DocRun] {
        try ListBlock.read(
            listPtr, kind: FLASH_LIST_KIND_PAGE_DOCUMENT.rawValue,
            minimumRecordSize: MemoryLayout<FlashDocRecord>.size
        ) { (list) throws(FlashError) in
            var out: [DocRun] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let r = list.record(i, as: FlashDocRecord.self)
                out.append(
                    DocRun(
                        block: DocBlockKind(rawValue: r.block) ?? .paragraph,
                        level: r.level,
                        blockNo: r.block_no,
                        style: DocStyle(rawValue: r.style),
                        number: r.number,
                        text: try list.text(r.text),
                        target: try list.text(r.target)
                    ))
            }
            return out
        }
    }
}
