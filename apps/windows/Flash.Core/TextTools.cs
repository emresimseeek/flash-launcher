using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Input to <see cref="Core.PutSnippet"/>.</summary>
public readonly record struct SnippetInput(long Id, string Name, string Keyword, string Text, string Tags = "");

/// <summary>Input to <see cref="Core.PutQuicklink"/>.</summary>
public readonly record struct QuicklinkInput(
    long Id,
    string Name,
    string Link,
    string OpenWith = "",
    string Tags = "",
    bool OpensInFlash = false,
    bool PreferExistingTab = false);

/// <summary>Whether a quicklink target is a URL or a filesystem path.</summary>
public enum QuicklinkLinkKind : uint
{
    /// <summary>URL with RFC 3986 scheme.</summary>
    Url = 1,
    /// <summary>Filesystem path.</summary>
    Path = 2,
}

/// <summary>Output of <see cref="Core.LinkTarget"/>.</summary>
public readonly record struct LinkTarget(QuicklinkLinkKind Kind, string Target);

/// <summary>One argument declaration returned by <see cref="Core.ItemArguments"/>.</summary>
public sealed record ArgumentSpec(string Name, string DefaultValue, IReadOnlyList<string> Options, bool IsRequired);

/// <summary>Output of <see cref="Core.RenderQuicklink"/>.</summary>
public readonly record struct RenderedQuicklink(
    string Link,
    string Launch,
    QuicklinkLinkKind Kind,
    bool OpensInFlash = false,
    bool PreferExistingTab = false);

/// <summary>One recent-delete time window returned by <see cref="Core.ClipRecentWindows"/>.</summary>
public readonly record struct ClipRecentWindow(long WithinMs, string Title);

/// <summary>One encoded QR code returned by <see cref="QrCode.Encode"/>.</summary>
public sealed record QrCode(int Size, int Version, string Modules)
{
    /// <summary>Stateless Level M QR encoder.</summary>
    public static unsafe QrCode Encode(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var bytes = Encoding.UTF8.GetBytes(text);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = bytes)
        {
            status = NativeMethods.flash_qr_encode(p, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(
            block,
            FlashListKind.QrCode,
            sizeof(FlashQrRecord),
            static (record, buf, textOffset) => new QrCode(
                (int)MemoryMarshal.Read<uint>(record),
                (int)MemoryMarshal.Read<uint>(record[4..]),
                ListBlock.Text(record, 8, buf, textOffset)));
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, $"qr encode returned {items.Count} records", "");
        }
        return items[0];
    }
}

/// <summary>Import source format.</summary>
public enum ImportSource : uint
{
    /// <summary>Single auto-detected file.</summary>
    File = 1,
    /// <summary>Alfred snippets folder.</summary>
    Alfred = 2,
    /// <summary>Espanso match folder.</summary>
    Espanso = 3,
    /// <summary>TextExpander CSV file.</summary>
    TextExpanderCsv = 4,
}

/// <summary>Import item resolution status.</summary>
public enum ImportStatus : uint
{
    /// <summary>Will be added intact.</summary>
    New = 1,
    /// <summary>Skipped as duplicate.</summary>
    Duplicate = 2,
    /// <summary>Snippet added without conflicting keyword.</summary>
    WithoutKeyword = 3,
    /// <summary>Skipped due to invalid fields.</summary>
    Invalid = 4,
    /// <summary>Skipped because store cap was reached.</summary>
    OverCap = 5,
}

/// <summary>Export kind.</summary>
public enum ExportKind : uint
{
    /// <summary>Raycast-shaped snippets JSON.</summary>
    SnippetsJson = 1,
    /// <summary>Raycast-shaped quicklinks JSON.</summary>
    QuicklinksJson = 2,
    /// <summary>Full Flash backup JSON.</summary>
    Backup = 3,
}

/// <summary>One input file for import preview/apply.</summary>
public sealed record ImportFile(string Name, byte[] Bytes);

/// <summary>Summary counts returned by import preview/apply and backup restore.</summary>
public readonly record struct ImportCounts(
    uint Added,
    uint Duplicates,
    uint WithoutKeyword,
    uint Invalid,
    uint OverCap,
    uint KeptPlaceholders,
    uint OptionsIgnored,
    uint ConfigSkipped)
{
    internal static ImportCounts FromNative(FlashImportCounts c) => new(
        c.added, c.duplicates, c.without_keyword, c.invalid, c.over_cap,
        c.kept_placeholders, c.options_ignored, c.config_skipped);
}

/// <summary>One item in an import preview list.</summary>
public sealed record ImportItem(
    uint Kind,
    ImportStatus Status,
    string Name,
    string Keyword,
    string Preview,
    string Link,
    string Tags);

/// <summary>Combined counts and preview items for an import.</summary>
public sealed record ImportPreview(ImportCounts Counts, IReadOnlyList<ImportItem> Items);

/// <summary>Output of <see cref="Core.Export"/>.</summary>
public sealed record ExportedFile(string Bytes, string FileName);

public sealed partial class Core
{
    /// <summary>Adds (Id == 0) or updates (Id &gt; 0) a snippet with optional keyword and tags.</summary>
    public unsafe long PutSnippet(SnippetInput input)
    {
        var nameBytes = Encoding.UTF8.GetBytes(input.Name ?? "");
        var kwBytes = Encoding.UTF8.GetBytes(input.Keyword ?? "");
        var textBytes = Encoding.UTF8.GetBytes(input.Text ?? "");
        var tagsBytes = Encoding.UTF8.GetBytes(input.Tags ?? "");
        long id = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* k = kwBytes)
        fixed (byte* t = textBytes)
        fixed (byte* g = tagsBytes)
        {
            var raw = new FlashSnippetInput
            {
                struct_size = (uint)sizeof(FlashSnippetInput),
                reserved = 0,
                id = input.Id,
                name = new FlashStr { ptr = n, len = (nuint)nameBytes.Length },
                keyword = new FlashStr { ptr = k, len = (nuint)kwBytes.Length },
                text = new FlashStr { ptr = t, len = (nuint)textBytes.Length },
                tags = new FlashStr { ptr = g, len = (nuint)tagsBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_snippet_put(lease.Raw, &raw, &id, &error);
        }
        FlashException.Check(status, error);
        return id;
    }

    /// <summary>Adds (Id == 0) or updates (Id &gt; 0) a quicklink with optional Open With and tags.</summary>
    public unsafe long PutQuicklink(QuicklinkInput input)
    {
        var nameBytes = Encoding.UTF8.GetBytes(input.Name ?? "");
        var linkBytes = Encoding.UTF8.GetBytes(input.Link ?? "");
        var openBytes = Encoding.UTF8.GetBytes(input.OpenWith ?? "");
        var tagsBytes = Encoding.UTF8.GetBytes(input.Tags ?? "");
        long id = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* l = linkBytes)
        fixed (byte* o = openBytes)
        fixed (byte* g = tagsBytes)
        {
            var raw = new FlashQuicklinkInput
            {
                struct_size = (uint)sizeof(FlashQuicklinkInput),
                reserved = 0,
                id = input.Id,
                name = new FlashStr { ptr = n, len = (nuint)nameBytes.Length },
                link = new FlashStr { ptr = l, len = (nuint)linkBytes.Length },
                open_with = new FlashStr { ptr = o, len = (nuint)openBytes.Length },
                tags = new FlashStr { ptr = g, len = (nuint)tagsBytes.Length },
                opens_in = input.OpensInFlash
                    ? NativeMethods.FLASH_QUICKLINK_OPENS_IN_FLASH
                    : NativeMethods.FLASH_QUICKLINK_OPENS_IN_DEFAULT,
                reserved2 = 0,
                flags = input.PreferExistingTab
                    ? NativeMethods.FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB
                    : 0u,
                reserved3 = 0,
            };
            using var lease = Acquire();
            status = NativeMethods.flash_quicklink_put(lease.Raw, &raw, &id, &error);
        }
        FlashException.Check(status, error);
        return id;
    }

    /// <summary>Classifies a quicklink template and returns its Open With probe target.</summary>
    public unsafe LinkTarget LinkTarget(string link)
    {
        ArgumentNullException.ThrowIfNull(link);
        var linkBytes = Encoding.UTF8.GetBytes(link);
        uint kind = 0;
        FlashStr target = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = linkBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_link_target(lease.Raw, p, (nuint)linkBytes.Length, &kind, &target, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return new LinkTarget((QuicklinkLinkKind)kind, Strings.Read(target));
        }
        finally
        {
            NativeMethods.flash_string_free(target);
        }
    }

    /// <summary>Returns the argument declarations of <paramref name="itemKey"/>.</summary>
    public unsafe IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var keyBytes = Encoding.UTF8.GetBytes(itemKey);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = keyBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_item_arguments(lease.Raw, p, (nuint)keyBytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Arguments,
            sizeof(FlashArgumentRecord),
            static (record, buf, textOffset) =>
            {
                var optStr = ListBlock.Text(record, 16, buf, textOffset);
                IReadOnlyList<string> opts = optStr.Length == 0 ? [] : optStr.Split('\n');
                return new ArgumentSpec(
                    ListBlock.Text(record, 0, buf, textOffset),
                    ListBlock.Text(record, 8, buf, textOffset),
                    opts,
                    (MemoryMarshal.Read<uint>(record[24..]) & NativeMethods.FLASH_ARGUMENT_FLAG_REQUIRED) != 0);
            });
    }

    /// <summary>Renders quicklink <paramref name="id"/> with <paramref name="request"/>.</summary>
    public unsafe RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default)
    {
        var wordsBytes = string.IsNullOrEmpty(request.DateWords)
            ? []
            : Encoding.UTF8.GetBytes(request.DateWords);
        var argList = request.ArgumentValues;
        var argCount = argList?.Count ?? 0;
        var encodedArgs = new byte[argCount][];
        var total = 0;
        for (var i = 0; i < argCount; i++)
        {
            encodedArgs[i] = Encoding.UTF8.GetBytes(argList![i] ?? "");
            total += encodedArgs[i].Length;
        }
        var joined = new byte[total];
        var starts = new int[argCount];
        var pos = 0;
        for (var i = 0; i < argCount; i++)
        {
            starts[i] = pos;
            encodedArgs[i].CopyTo(joined, pos);
            pos += encodedArgs[i].Length;
        }
        var strs = new FlashStr[argCount];
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* w = wordsBytes)
        fixed (byte* j = joined)
        fixed (FlashStr* argPtr = strs)
        {
            for (var i = 0; i < argCount; i++)
            {
                strs[i] = new FlashStr { ptr = j + starts[i], len = (nuint)encodedArgs[i].Length };
            }
            var raw = new FlashSnippetRenderRequest
            {
                struct_size = (uint)sizeof(FlashSnippetRenderRequest),
                flags = request.ClipboardUnrecorded
                    ? NativeMethods.FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
                    : 0u,
                utc_offset_s = request.UtcOffsetSeconds,
                reserved = 0,
                date_words = new FlashStr { ptr = w, len = (nuint)wordsBytes.Length },
                argument_values = argCount > 0 ? argPtr : null,
                argument_count = (uint)argCount,
                reserved2 = 0,
            };
            using var lease = Acquire();
            status = NativeMethods.flash_quicklink_render(lease.Raw, id, &raw, &block, &error);
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(
            block,
            FlashListKind.QuicklinkRender,
            sizeof(FlashQuicklinkRenderRecord),
            static (record, buf, textOffset) => new RenderedQuicklink(
                ListBlock.Text(record, 0, buf, textOffset),
                ListBlock.Text(record, 8, buf, textOffset),
                (QuicklinkLinkKind)MemoryMarshal.Read<uint>(record[16..]),
                record.Length >= sizeof(FlashQuicklinkRenderRecordV2)
                    && (MemoryMarshal.Read<uint>(record[24..]) & NativeMethods.FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH) != 0,
                record.Length >= sizeof(FlashQuicklinkRenderRecordV2)
                    && (MemoryMarshal.Read<uint>(record[24..]) & NativeMethods.FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB) != 0));
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, $"quicklink render returned {items.Count} records", "");
        }
        return items[0];
    }

    /// <summary>Sets or clears the custom title of clipboard entry <paramref name="id"/>.</summary>
    public unsafe void SetClipTitle(string id, string title)
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(title);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var titleBytes = Encoding.UTF8.GetBytes(title);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ip = idBytes)
        fixed (byte* tp = titleBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_clip_set_title(
                lease.Raw, ip, (nuint)idBytes.Length, tp, (nuint)titleBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Returns the fixed recent-delete time windows.</summary>
    public unsafe IReadOnlyList<ClipRecentWindow> ClipRecentWindows()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_clip_recent_windows(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.ClipWindows,
            sizeof(FlashClipWindowRecord),
            static (record, buf, textOffset) => new ClipRecentWindow(
                MemoryMarshal.Read<long>(record),
                ListBlock.Text(record, 8, buf, textOffset)));
    }

    /// <summary>Deletes unpinned clips last used within the last <paramref name="withinMs"/> ms.</summary>
    public unsafe ulong DeleteRecentClips(long withinMs)
    {
        ulong removed = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_clip_delete_recent(lease.Raw, withinMs, &removed, &error);
        }
        FlashException.Check(status, error);
        return removed;
    }

    /// <summary>Parses and plans an import without modifying snippets or quicklinks.</summary>
    public ImportPreview PreviewImport(ImportSource source, IReadOnlyList<ImportFile> files) =>
        RunImport(source, files, apply: false);

    /// <summary>Parses, plans, and commits an import.</summary>
    public ImportPreview ApplyImport(ImportSource source, IReadOnlyList<ImportFile> files) =>
        RunImport(source, files, apply: true);

    private unsafe ImportPreview RunImport(ImportSource source, IReadOnlyList<ImportFile> files, bool apply)
    {
        ArgumentNullException.ThrowIfNull(files);
        var count = files.Count;
        var nameArr = new byte[count][];
        var totalNames = 0;
        var totalData = 0;
        for (var i = 0; i < count; i++)
        {
            nameArr[i] = Encoding.UTF8.GetBytes(files[i].Name ?? "");
            totalNames += nameArr[i].Length;
            totalData += files[i].Bytes.Length;
        }
        var joinedNames = new byte[totalNames];
        var joinedData = new byte[totalData];
        var nameStarts = new int[count];
        var dataStarts = new int[count];
        var np = 0;
        var dp = 0;
        for (var i = 0; i < count; i++)
        {
            nameStarts[i] = np;
            nameArr[i].CopyTo(joinedNames, np);
            np += nameArr[i].Length;
            dataStarts[i] = dp;
            files[i].Bytes.CopyTo(joinedData, dp);
            dp += files[i].Bytes.Length;
        }
        var nativeFiles = new FlashImportFile[count];
        FlashImportCounts rawCounts = default;
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* jn = joinedNames)
        fixed (byte* jd = joinedData)
        fixed (FlashImportFile* fp = nativeFiles)
        {
            for (var i = 0; i < count; i++)
            {
                nativeFiles[i] = new FlashImportFile
                {
                    name = new FlashStr { ptr = jn + nameStarts[i], len = (nuint)nameArr[i].Length },
                    bytes = new FlashBytes { ptr = jd + dataStarts[i], len = (nuint)files[i].Bytes.Length },
                };
            }
            var req = new FlashImportRequest
            {
                struct_size = (uint)sizeof(FlashImportRequest),
                source = (uint)source,
                files = count > 0 ? fp : null,
                file_count = (nuint)count,
            };
            using var lease = Acquire();
            status = apply
                ? NativeMethods.flash_import_apply(lease.Raw, &req, &rawCounts, &block, &error)
                : NativeMethods.flash_import_preview(lease.Raw, &req, &rawCounts, &block, &error);
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(
            block,
            FlashListKind.ImportPreview,
            sizeof(FlashImportItemRecord),
            static (record, buf, textOffset) => new ImportItem(
                MemoryMarshal.Read<uint>(record),
                (ImportStatus)MemoryMarshal.Read<uint>(record[4..]),
                ListBlock.Text(record, 8, buf, textOffset),
                ListBlock.Text(record, 16, buf, textOffset),
                ListBlock.Text(record, 24, buf, textOffset),
                ListBlock.Text(record, 32, buf, textOffset),
                ListBlock.Text(record, 40, buf, textOffset)));
        return new ImportPreview(ImportCounts.FromNative(rawCounts), items);
    }

    /// <summary>Exports snippets JSON, quicklinks JSON, or a full Flash backup JSON.</summary>
    public unsafe ExportedFile Export(ExportKind kind)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_export(lease.Raw, (uint)kind, &block, &error);
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(
            block,
            FlashListKind.Export,
            sizeof(FlashExportRecord),
            static (record, buf, textOffset) => new ExportedFile(
                ListBlock.Text(record, 0, buf, textOffset),
                ListBlock.Text(record, 8, buf, textOffset)));
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, $"export returned {items.Count} records", "");
        }
        return items[0];
    }

    /// <summary>Restores a Flash backup JSON.</summary>
    public unsafe ImportCounts RestoreBackup(byte[] jsonBytes)
    {
        ArgumentNullException.ThrowIfNull(jsonBytes);
        FlashImportCounts rawCounts = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = jsonBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_backup_restore(lease.Raw, p, (nuint)jsonBytes.Length, &rawCounts, &error);
        }
        FlashException.Check(status, error);
        return ImportCounts.FromNative(rawCounts);
    }
}
