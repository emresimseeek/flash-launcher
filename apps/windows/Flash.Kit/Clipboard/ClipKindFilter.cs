using Flash.Core;

namespace Flash.Kit.Clipboard;

/// <summary>The clipboard scope's kind filter, in the order Tab steps through it.</summary>
public enum ClipKindFilter
{
    /// <summary>Every clip.</summary>
    All,
    /// <summary>Text clips only.</summary>
    Text,
    /// <summary>Image clips only.</summary>
    Images,
    /// <summary>File-list clips only.</summary>
    Files,
}

/// <summary>The kind filter's titles, its core bits and its Tab steps.</summary>
public static class ClipKindFilters
{
    private static readonly ClipKindFilter[] _order = [ClipKindFilter.All, ClipKindFilter.Text, ClipKindFilter.Images, ClipKindFilter.Files];

    /// <summary>The picker's name for a screen reader.</summary>
    public const string PickerName = "Clip type";

    /// <summary>Every filter in display order.</summary>
    public static IReadOnlyList<ClipKindFilter> All => _order;

    /// <summary>The filter's title in the picker.</summary>
    public static string Title(ClipKindFilter filter) => filter switch
    {
        ClipKindFilter.Text => "Text",
        ClipKindFilter.Images => "Images",
        ClipKindFilter.Files => "Files",
        _ => "All Types",
    };

    /// <summary>The clip kinds the core keeps for the filter; none narrows nothing.</summary>
    public static ClipKinds Kinds(ClipKindFilter filter) => filter switch
    {
        ClipKindFilter.Text => ClipKinds.Text,
        ClipKindFilter.Images => ClipKinds.Image,
        ClipKindFilter.Files => ClipKinds.Files,
        _ => ClipKinds.All,
    };

    /// <summary>The filter's place in <see cref="All"/>; the first place for a value outside it.</summary>
    public static int IndexOf(ClipKindFilter filter) => Math.Max(Array.IndexOf(_order, filter), 0);

    /// <summary>The filter <paramref name="delta"/> steps from <paramref name="filter"/>, wrapping at both ends.</summary>
    public static ClipKindFilter Step(ClipKindFilter filter, int delta)
    {
        var count = _order.Length;
        return _order[((IndexOf(filter) + delta) % count + count) % count];
    }
}
