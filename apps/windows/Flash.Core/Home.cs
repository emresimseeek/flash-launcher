using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>How many rows each part of a home block has, in row order.</summary>
/// <param name="FlashRows">Rows 0 .. FlashRows - 1: flash's own rows (the release notes; on a cold start the settings row).</param>
/// <param name="Pinned">The pinned rows that follow.</param>
/// <param name="Suggested">The suggested rows that follow.</param>
/// <param name="Commands">flash's own command rows after the suggested ones; only with a fill count.</param>
/// <param name="Notices">Store safety/staleness notice rows shown at the top of the home block.</param>
/// <param name="Upcoming">Up Next calendar event rows right after Notices.</param>
/// <param name="UpcomingValidSeconds">Seconds until the Up Next section expires (0 when none).</param>
/// <param name="Recent">Most recently launched items shown right after Pinned and before Suggested.</param>
public readonly record struct HomeSections(
    int FlashRows,
    int Pinned,
    int Suggested,
    int Commands = 0,
    int Notices = 0,
    int Upcoming = 0,
    int UpcomingValidSeconds = 0,
    int Recent = 0);

/// <summary>How the rows of one search block split into its parts, in row order.</summary>
/// <param name="Results">Rows 0 .. Results - 1.</param>
/// <param name="Files">The file rows of a root block that follow.</param>
/// <param name="Fallbacks">The fallback rows that end a root block.</param>
/// <param name="Pinned">Of Results, how many lead a clipboard block as pinned clips; 0 elsewhere.</param>
public readonly record struct BlockSections(int Results, int Files, int Fallbacks, int Pinned = 0);

/// <summary>The empty window: its block, the item key behind a shown row, pins and hidden suggestions.
/// Pins and hidden items live in config.toml <c>[home]</c>; every change is followed by a
/// <see cref="SettingsChangedEvent"/> for <c>home</c>.</summary>
public sealed partial class Core
{
    /// <summary>Builds the empty window's block now, on the caller's thread, from RAM only. It supersedes any
    /// running search and is the block <see cref="Activate"/> and <see cref="RowItemKey"/> resolve until a newer
    /// search is delivered; no <see cref="ResultsEvent"/> comes for it. The caller disposes the block.</summary>
    /// <param name="suggestionLimit">Suggestions wanted, 1-12; 0 means the setting.</param>
    /// <param name="whatsNew">Put the release-notes row first.</param>
    /// <param name="fillRows">Add flash's own commands after the suggestions until the block holds this many
    /// rows, at most 64; 0 keeps the three-part block.</param>
    /// <param name="includeRecent">Include up to 5 most recently launched items above Suggested.</param>
    public unsafe (ResultBlock Block, HomeSections Sections) Home(
        uint suggestionLimit = 0, bool whatsNew = false, uint fillRows = 0, bool includeRecent = false)
    {
        uint flags = 0;
        if (whatsNew)
        {
            flags |= NativeMethods.FLASH_HOME_FLAG_WHATS_NEW;
        }
        if (includeRecent)
        {
            flags |= NativeMethods.FLASH_HOME_FLAG_RECENT;
        }
        var request = new FlashHomeRequest
        {
            struct_size = (uint)sizeof(FlashHomeRequest),
            suggestion_limit = suggestionLimit,
            flags = flags,
            fill_rows = fillRows,
        };
        FlashResultHeader* block = null;
        FlashHomeSections sections;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_home(
                lease.Raw, &request, &block, &sections, (uint)sizeof(FlashHomeSections), &error);
        }
        FlashException.Check(status, error);
        if (block == null)
        {
            throw new FlashException(FlashErrorKind.Internal, "flash_home returned no block", "");
        }
        if (sections.struct_size != (uint)sizeof(FlashHomeSections))
        {
            NativeMethods.flash_results_free(block);
            throw new FlashException(FlashErrorKind.Internal, $"flash_home wrote {sections.struct_size} section bytes", "");
        }
        var taken = ResultBlock.Take(block);
        return (taken, new HomeSections(
            (int)sections.flash_rows,
            (int)sections.pinned,
            (int)sections.suggested,
            (int)sections.commands,
            (int)sections.notices,
            (int)sections.upcoming,
            (int)sections.upcoming_valid_s,
            (int)sections.recent));
    }

    /// <summary>How the rows of block <paramref name="blockNo"/> of <paramref name="queryNo"/> split into Results,
    /// Files and the fallback rows, resolved as <see cref="Activate"/> resolves the block. A superseded block is
    /// <see cref="FlashErrorKind.NotFound"/>, an empty-window block <see cref="FlashErrorKind.InvalidArgument"/>.</summary>
    public unsafe BlockSections BlockSections(ulong queryNo, ulong blockNo)
    {
        FlashBlockSections sections;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_block_sections(
                lease.Raw, queryNo, blockNo, &sections, (uint)sizeof(FlashBlockSections), &error);
        }
        FlashException.Check(status, error);
        var pinned = sections.struct_size >= (uint)sizeof(FlashBlockSections) ? (int)sections.pinned : 0;
        return new BlockSections((int)sections.results, (int)sections.files, (int)sections.fallbacks, pinned);
    }

    /// <summary>The item key (<c>plugin:stable-id</c>) of <paramref name="row"/> of block <paramref name="blockNo"/> of
    /// <paramref name="queryNo"/>, resolved as <see cref="Activate"/> resolves it; it records nothing. It may hold a
    /// file path: never log it.</summary>
    public unsafe string RowItemKey(ulong queryNo, ulong blockNo, uint row)
    {
        FlashStr key;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_row_item_key(lease.Raw, queryNo, blockNo, row, &key, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(key);
        }
        finally
        {
            NativeMethods.flash_string_free(key);
        }
    }

    /// <summary>Pins an app, command or quicklink at <paramref name="position"/>: the index it gets in the list
    /// without itself, so one up is its index minus one. <see cref="uint.MaxValue"/> appends; a pinned item moves.</summary>
    public unsafe void SetPin(string itemKey, uint position = uint.MaxValue)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var bytes = Encoding.UTF8.GetBytes(itemKey);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_pin_set(lease.Raw, ptr, (nuint)bytes.Length, position, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Unpins an item; one that is not pinned throws NotFound.</summary>
    public unsafe void RemovePin(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_pin_remove((Native.FlashCore*)c, a, al, e));

    /// <summary>The pins in order, as config.toml lists them, missing items included.</summary>
    public unsafe IReadOnlyList<string> Pins()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_pin_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Pins,
            sizeof(FlashPinRecord),
            static (record, bytes, textOffset) => ListBlock.Text(record, 0, bytes, textOffset));
    }

    /// <summary>Never suggests this app or command again; typing still finds it.</summary>
    public unsafe void HideSuggestion(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_suggestion_hide((Native.FlashCore*)c, a, al, e));

    /// <summary>Lets every hidden item be suggested again.</summary>
    public unsafe void UnhideAllSuggestions()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_suggestion_unhide_all(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Disables <paramref name="itemKey"/> so root search and the empty window omit it.</summary>
    public unsafe void DisableItem(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_item_disable((Native.FlashCore*)c, a, al, e));

    /// <summary>Enables a disabled <paramref name="itemKey"/>; an unlisted key throws NotFound.</summary>
    public unsafe void EnableItem(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_item_enable((Native.FlashCore*)c, a, al, e));

    /// <summary>Every entry of <c>[root] disabled</c> in config order, with its current title and missing flag.</summary>
    public unsafe IReadOnlyList<DisabledItem> DisabledItems()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_disabled_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Disabled,
            sizeof(FlashDisabledRecord),
            static (record, bytes, textOffset) =>
            {
                var raw = MemoryMarshal.Read<FlashDisabledRecord>(record);
                return new DisabledItem(
                    ListBlock.Text(record, 0, bytes, textOffset),
                    ListBlock.Text(record, 8, bytes, textOffset),
                    (ushort)raw.kind,
                    (raw.flags & NativeMethods.FLASH_DISABLED_FLAG_MISSING) != 0);
            });
    }

    /// <summary>Every toggleable root source in registry order, with its display title and off state.</summary>
    public unsafe IReadOnlyList<RootSource> RootSources()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_root_sources(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.RootSources,
            sizeof(FlashRootSourceRecord),
            static (record, bytes, textOffset) =>
            {
                var raw = MemoryMarshal.Read<FlashRootSourceRecord>(record);
                return new RootSource(
                    ListBlock.Text(record, 0, bytes, textOffset),
                    ListBlock.Text(record, 8, bytes, textOffset),
                    (raw.flags & NativeMethods.FLASH_ROOT_SOURCE_FLAG_OFF) != 0);
            });
    }
}

/// <summary>One disabled item as <see cref="Core.DisabledItems"/> returns it.</summary>
/// <param name="ItemKey">The item key as <c>config.toml</c> lists it.</param>
/// <param name="Title">The item's title, or empty when missing.</param>
/// <param name="Kind">A <c>FlashRecordKind</c> value, or 0 when missing.</param>
/// <param name="IsMissing">True when no such item exists now.</param>
public sealed record DisabledItem(string ItemKey, string Title, ushort Kind, bool IsMissing);

/// <summary>One toggleable root source as <see cref="Core.RootSources"/> returns it.</summary>
/// <param name="Name">The source's plugin name (item-key prefix).</param>
/// <param name="Title">The display title for Settings.</param>
/// <param name="IsOff">True when <c>[root] sources_off</c> names this source.</param>
public sealed record RootSource(string Name, string Title, bool IsOff);
