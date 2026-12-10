using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Layout kind of a plugin result block.</summary>
public enum BlockLayoutKind : uint
{
    /// <summary>Standard vertical row list.</summary>
    List = 0,
    /// <summary>Two-dimensional card grid.</summary>
    Grid = 1,
    /// <summary>Chronological agenda grouped by day.</summary>
    Agenda = 2,
    /// <summary>KPI metric dashboard (`api >= 1.13`).</summary>
    Dashboard = 3,
}

/// <summary>Visual style of a plugin toast notification.</summary>
public enum PluginToastStyle : uint
{
    /// <summary>Completed successfully.</summary>
    Success = 0,
    /// <summary>Failed or errored.</summary>
    Failure = 1,
    /// <summary>In-progress spinner.</summary>
    Animated = 2,
}

/// <summary>Event delivered when a plugin emits a non-blocking toast or floating HUD.</summary>
public sealed record PluginToastEvent(
    string Plugin,
    string Id,
    PluginToastStyle Style,
    bool IsHud,
    string Title,
    string Message,
    string Icon) : FlashEvent;

/// <summary>Responsive launcher window preset requested by a plugin manifest or reply.</summary>
public enum WindowPreset : uint
{
    /// <summary>Standard monitor-responsive launcher size.</summary>
    Default = 0,
    /// <summary>Wider studio preset for visual editors, inspectors, and document tools.</summary>
    Studio = 1,
    /// <summary>Largest browser preset for embedded web/mini-browser surfaces.</summary>
    Browser = 2,
}

/// <summary>Summary of a block's layout returned by <see cref="Core.BlockLayout"/>.</summary>
public sealed record BlockLayoutInfo(
    BlockLayoutKind Kind,
    uint Columns,
    uint AspectW,
    uint AspectH,
    bool FitFill,
    bool SplitView = false,
    bool HasMore = false,
    bool HasFilter = false,
    bool HasEmptyView = false,
    bool DynamicPage = false,
    bool CellSwatch = false,
    bool CellGlyph = false,
    WindowPreset WindowPreset = WindowPreset.Default,
    bool FilterTabs = false,
    bool MultilineInput = false);

/// <summary>Kind of one record in a block layout list.</summary>
public enum LayoutRecordKind : uint
{
    /// <summary>Section header (e.g. agenda day heading).</summary>
    Section = 1,
    /// <summary>Item placement record.</summary>
    Item = 2,
    /// <summary>Header filter dropdown option.</summary>
    FilterOption = 3,
    /// <summary>Custom empty-state view.</summary>
    EmptyState = 4,
    /// <summary>Row badge chip.</summary>
    Badge = 5,
    /// <summary>Row semantic token icon.</summary>
    RowIcon = 6,
    /// <summary>Pagination cursor token.</summary>
    PaginationCursor = 7,
    /// <summary>Header filter dropdown placeholder.</summary>
    FilterPlaceholder = 8,
    /// <summary>Featured hero row pinned above a list, agenda, or dashboard (`api >= 1.13`).</summary>
    Hero = 9,
    /// <summary>Primary KPI metric for a dashboard or hero row (`api >= 1.13`).</summary>
    Metric = 10,
    /// <summary>Normalized sparkline points (0..1000) for a dashboard or hero row (`api >= 1.13`).</summary>
    Sparkline = 11,
    /// <summary>Radial gauge primitive (`api >= 1.14`).</summary>
    Gauge = 12,
    /// <summary>Capsule range bar (`api >= 1.14`).</summary>
    RangeBar = 13,
    /// <summary>360-degree directional compass (`api >= 1.14`).</summary>
    Compass = 14,
    /// <summary>Semicircular progress arc (`api >= 1.14`).</summary>
    ArcGauge = 15,
    /// <summary>Horizontal strip item (`api >= 1.14`).</summary>
    Strip = 16,
    /// <summary>WCAG 2.1 contrast preview (`api >= 1.14`).</summary>
    Contrast = 17,
    /// <summary>Image or sanitized inline SVG preview (`api >= 1.14`).</summary>
    ImagePreview = 18,
    /// <summary>Explicit Bento dashboard grid placement (`api >= 1.14`).</summary>
    Placement = 19,
    /// <summary>Block-level semantic backdrop token (`api >= 1.14`).</summary>
    Backdrop = 20,
    /// <summary>Block-level live progress bar (`api >= 1.14`).</summary>
    Progress = 21,
    /// <summary>Horizontal progress timeline (`api >= 1.14`).</summary>
    Timeline = 22,
    /// <summary>Host-ticked live countdown (`api >= 1.14`).</summary>
    Countdown = 23,
    /// <summary>Host-native document / PDF page preview (`api >= 1.14`).</summary>
    DocumentPage = 24,
    /// <summary>Tree inspector row hierarchy (`api >= 1.14`).</summary>
    RowHierarchy = 25,
}

/// <summary>One record returned by <see cref="Core.BlockLayout"/>.</summary>
public sealed record LayoutRecord(LayoutRecordKind Kind, uint Flags, uint Row, uint Count, string Text, string ImageRef)
{
    /// <summary>True when a swatch cell requires light ink (`#FFFFFF`) for WCAG contrast.</summary>
    public bool IsLightInk => (Flags & NativeMethods.FLASH_LAYOUT_ITEM_LIGHT_INK) != 0;

    /// <summary>Optional metric progress in permille (`0..1000`), decoded from `Count - 1` when `Count > 0`.</summary>
    public uint? ProgressPermille => Kind == LayoutRecordKind.Metric && Count > 0 ? Math.Min(Count - 1, 1000u) : null;

    /// <summary>Parsed `0..1000` sparkline points when <see cref="Kind"/> is <see cref="LayoutRecordKind.Sparkline"/>.</summary>
    public IReadOnlyList<ushort> SparklineValues
    {
        get
        {
            if (Kind != LayoutRecordKind.Sparkline || string.IsNullOrEmpty(Text))
            {
                return Array.Empty<ushort>();
            }
            var parts = Text.Split(',', StringSplitOptions.RemoveEmptyEntries);
            var list = new List<ushort>(parts.Length);
            foreach (var part in parts)
            {
                if (ushort.TryParse(part, System.Globalization.CultureInfo.InvariantCulture, out var val))
                {
                    list.Add(val);
                }
            }
            return list;
        }
    }
}

/// <summary>Resolution state of <see cref="Core.ImageOpen"/>.</summary>
public enum ImageOpenState : uint
{
    /// <summary>Image is verified and ready on disk.</summary>
    Ready = 0,
    /// <summary>Remote fetch is in flight; listen for PluginImage event.</summary>
    Loading = 1,
    /// <summary>Image reference or payload was refused.</summary>
    Refused = 2,
}

/// <summary>Sniffed image format returned by <see cref="Core.ImageOpen"/>.</summary>
public enum PluginImageType : uint
{
    /// <summary>No image available.</summary>
    None = 0,
    /// <summary>PNG image.</summary>
    Png = 1,
    /// <summary>GIF image.</summary>
    Gif = 2,
    /// <summary>JPEG image.</summary>
    Jpeg = 3,
}

/// <summary>Outcome of <see cref="Core.ImageOpen"/>.</summary>
public sealed record ImageOpenResult(ImageOpenState State, PluginImageType ImageType, uint SizeBytes, string Path);

/// <summary>Kind of a pushed plugin page.</summary>
public enum PageKind : uint
{
    /// <summary>Searchable list page.</summary>
    List = 1,
    /// <summary>Markdown detail page.</summary>
    Detail = 2,
    /// <summary>HTML reading page.</summary>
    Reading = 3,
    /// <summary>Structured form page.</summary>
    Form = 4,
}

/// <summary>Metadata about a pushed page returned by <see cref="Core.PageGet"/>.</summary>
public sealed record PageInfo(PageKind Kind, uint PageNo, uint Depth, bool Filter, uint KeepMs);

/// <summary>One compiled document run from <see cref="Core.PageGet"/> or <see cref="Core.PluginHelp"/>.</summary>
public sealed record DocRun(ushort Block, ushort Level, uint BlockNo, uint Style, uint Number, string Text, string Target);

/// <summary>One form record from <see cref="Core.PageGet"/>.</summary>
public sealed record FormRecord(uint Kind, uint FieldKind, uint Flags, uint FieldNo, uint Limit, string Id, string Title, string Value, string Hint);

/// <summary>One page-state record from <see cref="Core.PageState"/>.</summary>
public sealed record PageStateRecord(uint Kind, uint FieldNo, string Text, string Value);

/// <summary>Compiled page payload returned by <see cref="Core.PageGet"/>.</summary>
public sealed record PagePayload(PageInfo Info, IReadOnlyList<DocRun> Document, IReadOnlyList<FormRecord> Form);

public sealed partial class Core
{
    /// <summary>Reads layout metadata and optional layout records for a plugin result block.</summary>
    public unsafe (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo)
    {
        using var lease = Acquire();
        FlashBlockLayout raw = default;
        FlashListHeader* list = null;
        FlashError* err = null;
        FlashException.Check(
            NativeMethods.flash_block_layout(lease.Raw, queryNo, blockNo, &raw, (uint)sizeof(FlashBlockLayout), &list, &err),
            err);
        var windowPreset = (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_WINDOW_BROWSER) != 0
            ? WindowPreset.Browser
            : (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_WINDOW_STUDIO) != 0
                ? WindowPreset.Studio
                : WindowPreset.Default;
        var info = new BlockLayoutInfo(
            (BlockLayoutKind)raw.kind, raw.columns, raw.aspect_w, raw.aspect_h,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_FIT_FILL) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_SPLIT_VIEW) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_HAS_MORE) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_HAS_FILTER) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_HAS_EMPTY_VIEW) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_DYNAMIC_PAGE) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_CELL_SWATCH) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_CELL_GLYPH) != 0,
            windowPreset,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_FILTER_TABS) != 0,
            (raw.flags & NativeMethods.FLASH_LAYOUT_FLAG_MULTILINE_INPUT) != 0);
        if (list == null)
        {
            return (info, Array.Empty<LayoutRecord>());
        }
        var records = ListBlock.Read(
            list, FlashListKind.BlockLayout, sizeof(FlashLayoutRecord),
            static (rec, bytes, textOffset) => new LayoutRecord(
                (LayoutRecordKind)MemoryMarshal.Read<uint>(rec),
                MemoryMarshal.Read<uint>(rec[4..]),
                MemoryMarshal.Read<uint>(rec[8..]),
                MemoryMarshal.Read<uint>(rec[12..]),
                ListBlock.Text(rec, 16, bytes, textOffset),
                ListBlock.Text(rec, 24, bytes, textOffset)));
        return (info, records);
    }

    /// <summary>Resolves and verifies an image reference for <paramref name="plugin"/>.</summary>
    public unsafe ImageOpenResult ImageOpen(string plugin, string imageRef)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(imageRef);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        var rBytes = Encoding.UTF8.GetBytes(imageRef);
        FlashImageInfo raw = default;
        FlashStr path = default;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        fixed (byte* rPtr = rBytes)
        {
            FlashException.Check(
                NativeMethods.flash_plugin_image_open(
                    lease.Raw, pPtr, (nuint)pBytes.Length, rPtr, (nuint)rBytes.Length,
                    &raw, (uint)sizeof(FlashImageInfo), &path, &err),
                err);
        }
        string pathStr;
        try
        {
            pathStr = Strings.Read(path);
        }
        finally
        {
            NativeMethods.flash_string_free(path);
        }
        return new ImageOpenResult((ImageOpenState)raw.state, (PluginImageType)raw.image_type, raw.size_bytes, pathStr);
    }

    /// <summary>Reads metadata and compiled content for a pushed page.</summary>
    public unsafe PagePayload PageGet(string plugin, uint pageNo)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        FlashPageInfo raw = default;
        FlashListHeader* list = null;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_page_get(
                    lease.Raw, pPtr, (nuint)pBytes.Length, pageNo,
                    &raw, (uint)sizeof(FlashPageInfo), &list, &err),
                err);
        }
        var info = new PageInfo(
            (PageKind)raw.kind, raw.page_no, raw.depth,
            (raw.flags & NativeMethods.FLASH_PAGE_FLAG_FILTER) != 0, raw.keep_ms);
        if (list == null)
        {
            return new PagePayload(info, Array.Empty<DocRun>(), Array.Empty<FormRecord>());
        }
        if (info.Kind == PageKind.Form)
        {
            var form = ListBlock.Read(
                list, FlashListKind.PageForm, sizeof(FlashFormRecord),
                static (rec, bytes, textOffset) => new FormRecord(
                    MemoryMarshal.Read<uint>(rec),
                    MemoryMarshal.Read<uint>(rec[4..]),
                    MemoryMarshal.Read<uint>(rec[8..]),
                    MemoryMarshal.Read<uint>(rec[12..]),
                    MemoryMarshal.Read<uint>(rec[16..]),
                    ListBlock.Text(rec, 20, bytes, textOffset),
                    ListBlock.Text(rec, 28, bytes, textOffset),
                    ListBlock.Text(rec, 36, bytes, textOffset),
                    ListBlock.Text(rec, 44, bytes, textOffset)));
            return new PagePayload(info, Array.Empty<DocRun>(), form);
        }
        var doc = ReadDocList(list);
        return new PagePayload(info, doc, Array.Empty<FormRecord>());
    }

    /// <summary>Lists page-level actions for <paramref name="plugin"/> and <paramref name="pageNo"/>.</summary>
    public unsafe IReadOnlyList<RowAction> PageActions(string plugin, uint pageNo)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        FlashListHeader* list = null;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_page_actions(lease.Raw, pPtr, (nuint)pBytes.Length, pageNo, &list, &err),
                err);
        }
        if (list == null)
        {
            return Array.Empty<RowAction>();
        }
        return ListBlock.Read(list, FlashListKind.RowActions, sizeof(FlashRowActionRecord), Decode)
            .OfType<RowAction>()
            .ToList();
    }

    /// <summary>Activates page action <paramref name="pick"/> on <paramref name="plugin"/> and <paramref name="pageNo"/>.</summary>
    public unsafe FlashAction PageActivate(string plugin, uint pageNo, uint pick)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        Native.FlashAction raw = default;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_page_activate(lease.Raw, pPtr, (nuint)pBytes.Length, pageNo, pick, &raw, &err),
                err);
        }
        string arg;
        try
        {
            arg = Strings.Read(raw.arg);
        }
        finally
        {
            NativeMethods.flash_string_free(raw.arg);
        }
        return FlashAction.FromNative(raw.kind, arg);
    }

    /// <summary>Closes <paramref name="pageNo"/> and every page above it (0 closes all), returning the new top.</summary>
    public unsafe uint PageClose(string plugin, uint pageNo)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        uint top = 0;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_page_close(lease.Raw, pPtr, (nuint)pBytes.Length, pageNo, &top, &err),
                err);
        }
        return top;
    }

    /// <summary>Reads and compiles <c>help.md</c> for <paramref name="plugin"/>.</summary>
    public unsafe IReadOnlyList<DocRun> PluginHelp(string plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        FlashListHeader* list = null;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_plugin_help(lease.Raw, pPtr, (nuint)pBytes.Length, &list, &err),
                err);
        }
        return list == null ? Array.Empty<DocRun>() : ReadDocList(list);
    }

    /// <summary>Reads the current page state records for a form page.</summary>
    public unsafe IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        FlashListHeader* list = null;
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        {
            FlashException.Check(
                NativeMethods.flash_page_state(lease.Raw, pPtr, (nuint)pBytes.Length, pageNo, &list, &err),
                err);
        }
        if (list == null)
        {
            return Array.Empty<PageStateRecord>();
        }
        return ListBlock.Read(
            list, FlashListKind.PageState, sizeof(FlashPageStateRecord),
            static (rec, bytes, textOffset) => new PageStateRecord(
                MemoryMarshal.Read<uint>(rec),
                MemoryMarshal.Read<uint>(rec[4..]),
                ListBlock.Text(rec, 8, bytes, textOffset),
                ListBlock.Text(rec, 16, bytes, textOffset)));
    }

    /// <summary>Validates and submits a form page's values.</summary>
    public unsafe void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(values);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        var entries = values.ToArray();
        var fieldBufs = new byte[entries.Length][];
        var valBufs = new byte[entries.Length][];
        var handles = new GCHandle[entries.Length * 2];
        var native = new FlashFormValue[entries.Length];
        try
        {
            for (var i = 0; i < entries.Length; i++)
            {
                fieldBufs[i] = Encoding.UTF8.GetBytes(entries[i].Key);
                valBufs[i] = Encoding.UTF8.GetBytes(entries[i].Value);
                handles[i * 2] = GCHandle.Alloc(fieldBufs[i], GCHandleType.Pinned);
                handles[(i * 2) + 1] = GCHandle.Alloc(valBufs[i], GCHandleType.Pinned);
                native[i] = new FlashFormValue
                {
                    field = new FlashStr { ptr = (byte*)handles[i * 2].AddrOfPinnedObject(), len = (nuint)fieldBufs[i].Length },
                    value = new FlashStr { ptr = (byte*)handles[(i * 2) + 1].AddrOfPinnedObject(), len = (nuint)valBufs[i].Length },
                };
            }
            FlashError* err = null;
            fixed (byte* pPtr = pBytes)
            fixed (FlashFormValue* vPtr = native)
            {
                FlashException.Check(
                    NativeMethods.flash_form_submit(
                        lease.Raw, pPtr, (nuint)pBytes.Length, pageNo,
                        entries.Length == 0 ? null : vPtr, (nuint)entries.Length, &err),
                    err);
            }
        }
        finally
        {
            foreach (var h in handles)
            {
                if (h.IsAllocated)
                {
                    h.Free();
                }
            }
        }
    }

    /// <summary>Requests recipient suggestions for a recipients field.</summary>
    public unsafe void FormSuggest(string plugin, uint pageNo, uint fieldNo, string text)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(text);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        var tBytes = Encoding.UTF8.GetBytes(text);
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        fixed (byte* tPtr = tBytes)
        {
            FlashException.Check(
                NativeMethods.flash_form_suggest(
                    lease.Raw, pPtr, (nuint)pBytes.Length, pageNo, fieldNo,
                    tPtr, (nuint)tBytes.Length, &err),
                err);
        }
    }

    /// <summary>Reads the compiled split-view detail document for a plugin row.</summary>
    public unsafe IReadOnlyList<DocRun> PluginRowDetail(ulong queryNo, ulong blockNo, uint row)
    {
        using var lease = Acquire();
        FlashListHeader* list = null;
        FlashError* err = null;
        FlashException.Check(
            NativeMethods.flash_plugin_row_detail(lease.Raw, queryNo, blockNo, row, &list, &err),
            err);
        return list == null ? Array.Empty<DocRun>() : ReadDocList(list);
    }

    /// <summary>Activates plugin row action <paramref name="actionIndex"/> (0-based, up to 20 actions).</summary>
    public unsafe FlashAction ActivatePluginAction(ulong queryNo, ulong blockNo, uint row, uint actionIndex)
    {
        Native.FlashAction action;
        FlashError* err = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_activate_plugin_action(
                lease.Raw, queryNo, blockNo, row, actionIndex, &action, &err);
        }
        try
        {
            FlashException.Check(status, err);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }

    /// <summary>Test hook: feeds a JSON reply line into an installed plugin without spawning a process.</summary>
    public unsafe void TestPluginFeed(string plugin, string kind, string json)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(kind);
        ArgumentNullException.ThrowIfNull(json);
        using var lease = Acquire();
        var pBytes = Encoding.UTF8.GetBytes(plugin);
        var kBytes = Encoding.UTF8.GetBytes(kind);
        var jBytes = Encoding.UTF8.GetBytes(json);
        FlashError* err = null;
        fixed (byte* pPtr = pBytes)
        fixed (byte* kPtr = kBytes)
        fixed (byte* jPtr = jBytes)
        {
            FlashException.Check(
                NativeMethods.flash_test_plugin_feed(
                    lease.Raw, pPtr, (nuint)pBytes.Length,
                    kPtr, (nuint)kBytes.Length,
                    jPtr, (nuint)jBytes.Length, &err),
                err);
        }
    }

    private static unsafe IReadOnlyList<DocRun> ReadDocList(FlashListHeader* list) =>
        ListBlock.Read(
            list, FlashListKind.PageDocument, sizeof(FlashDocRecord),
            static (rec, bytes, textOffset) => new DocRun(
                MemoryMarshal.Read<ushort>(rec),
                MemoryMarshal.Read<ushort>(rec[2..]),
                MemoryMarshal.Read<uint>(rec[4..]),
                MemoryMarshal.Read<uint>(rec[8..]),
                MemoryMarshal.Read<uint>(rec[12..]),
                ListBlock.Text(rec, 16, bytes, textOffset),
                ListBlock.Text(rec, 24, bytes, textOffset)));
}
