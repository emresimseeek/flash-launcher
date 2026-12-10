using System.Buffers.Binary;
using System.Globalization;
using Flash.Core;
using Flash.Kit.Apps;

namespace Flash.Kit.Clipboard;

/// <summary>What the inspector's canvas draws.</summary>
public enum ClipPreviewBody
{
    /// <summary>Nothing: no clip is selected.</summary>
    Empty,
    /// <summary>Prose, code or a link.</summary>
    Text,
    /// <summary>A colour swatch over its values.</summary>
    Color,
    /// <summary>The clip's image file.</summary>
    Image,
    /// <summary>The copied paths, one per line.</summary>
    Files,
}

/// <summary>The clipboard inspector's content for one clip: the canvas and the information rows.</summary>
/// <param name="Body">What the canvas draws.</param>
/// <param name="Text">The canvas text: the clip's text, a colour's values or the paths.</param>
/// <param name="ColorRgb">A colour clip's 0xRRGGBB value.</param>
/// <param name="ImagePath">An image clip's PNG file, or null.</param>
/// <param name="Source">The application the clip came from.</param>
/// <param name="ContentType">What kind of content it is.</param>
/// <param name="Details">Its size: characters and lines, pixels, or files.</param>
/// <param name="Copied">When it was copied.</param>
/// <param name="LinkHost">A link's host, or empty.</param>
/// <param name="IsMonospace">Whether the canvas text is code-like.</param>
public sealed record ClipPreview(
    ClipPreviewBody Body,
    string Text,
    uint ColorRgb,
    string? ImagePath,
    string Source,
    string ContentType,
    string Details,
    string Copied,
    string LinkHost,
    bool IsMonospace)
{
    /// <summary>The inspector with nothing selected.</summary>
    public static ClipPreview Empty { get; } = new(ClipPreviewBody.Empty, "", 0, null, "", "", "", "", "", false);

    /// <summary>An image clip's size from its file, which the canvas never draws it past.</summary>
    public (int Width, int Height)? ImagePixels { get; init; }
}

/// <summary>What the inspector reads about a clip beyond the clip itself, off the UI thread.</summary>
/// <param name="Pixels">An image clip's size from its file's header, or null when the file cannot be read.</param>
/// <param name="HomeFolder">The user's folder, written as "~" in paths.</param>
public sealed record ClipFacts((int Width, int Height)? Pixels, string HomeFolder);

/// <summary>A clip's inspector content built off the UI thread, and what the UI thread completes it from.</summary>
/// <param name="Preview">The content, its source and its age still empty.</param>
/// <param name="SourceApp">The source the clip recorded, which only the UI thread's app catalog can name.</param>
public sealed record ClipRead(ClipPreview Preview, string? SourceApp);

/// <summary>Builds the clipboard inspector's content, as the Mac app's studio pane shows it.</summary>
public static class ClipPreviews
{
    /// <summary>The source shown when the clip names none.</summary>
    public const string UnknownSource = "Clipboard";

    /// <summary>The information table's header.</summary>
    public const string InformationHeader = "INFORMATION";

    /// <summary>The information table's keys, top to bottom.</summary>
    public static IReadOnlyList<string> InformationKeys { get; } = ["Application", "Content Type", "Details", "Copied"];

    /// <summary>The information rows the inspector shows: a key with no value is left out, and an empty preview
    /// has none.</summary>
    public static IReadOnlyList<(string Key, string Value)> Information(ClipPreview preview)
    {
        ArgumentNullException.ThrowIfNull(preview);
        if (preview.Body == ClipPreviewBody.Empty)
        {
            return [];
        }
        string[] values = [preview.Source, preview.ContentType, preview.Details, preview.Copied];
        return [.. InformationKeys.Zip(values).Where(pair => pair.Second.Length > 0)];
    }

    // Past this many characters the canvas stops; a clip can hold megabytes and the pane shows a screenful.
    private const int MaxPreviewCharacters = 16_384;

    // A row subtitle names its age last, after one of these.
    private static readonly string[] _ageSeparators = [" \u2022 ", " \u00B7 "];

    // A PNG file's signature and IHDR header: the width and height are the first fields of the first chunk.
    private const int PngWidthOffset = 16;
    private const int PngHeaderLength = 24;
    private static readonly byte[] _pngSignature = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

    // Text that opens like a structure, a declaration or a shell command reads as code.
    private static readonly string[] _codeStarts =
    [
        "{", "[", "<", "import ", "func ", "const ", "def ", "SELECT ", "git ", "curl ", "swift ", "cargo ",
    ];

    private static readonly string[] _codeMarks = ["=>", "();", "</"];

    /// <summary>The inspector's content for a clip read from the core, without what the UI thread adds.</summary>
    public static ClipRead From(Clip clip, ClipFacts facts)
    {
        ArgumentNullException.ThrowIfNull(clip);
        ArgumentNullException.ThrowIfNull(facts);
        var preview = clip.Kind switch
        {
            ClipKind.Image => ImagePreview(clip, facts),
            ClipKind.Files => FilesPreview(clip, facts),
            _ => TextPreview(clip.Text),
        };
        return new ClipRead(preview, clip.SourceApp);
    }

    /// <summary>The content the inspector shows: the read clip with its source's display name and its age.</summary>
    public static ClipPreview Shown(ClipRead read, string? sourceName, string copied)
    {
        ArgumentNullException.ThrowIfNull(read);
        return read.Preview with { Source = string.IsNullOrEmpty(sourceName) ? UnknownSource : sourceName, Copied = copied };
    }

    /// <summary>How long ago the clip was copied: the age its row's subtitle ends with, as the Mac app reads it;
    /// empty when the subtitle is, which leaves the line out of the table.</summary>
    public static string CopiedAge(string subtitle)
    {
        var trimmed = subtitle.Trim();
        foreach (var separator in _ageSeparators)
        {
            var at = trimmed.LastIndexOf(separator, StringComparison.Ordinal);
            if (at >= 0)
            {
                return trimmed[(at + separator.Length)..].Trim();
            }
        }
        return trimmed;
    }

    /// <summary>What the inspector shows from the row alone while the clip is read.</summary>
    public static ClipPreview Placeholder(string title, string subtitle) =>
        new(title.Length == 0 ? ClipPreviewBody.Empty : ClipPreviewBody.Text, title, 0, null,
            subtitle.Length == 0 ? UnknownSource : subtitle, UnknownSource, "", "", "", false);

    /// <summary>The 0xRRGGBB value of a "#rgb", "#rrggbb" or "#rrggbbaa" text, or null.</summary>
    public static uint? ParseHexColor(string text)
    {
        var trimmed = text.Trim();
        if (trimmed.Length < 2 || trimmed[0] != '#'
            || !uint.TryParse(trimmed.AsSpan(1), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var value))
        {
            return null;
        }
        return (trimmed.Length - 1) switch
        {
            3 => (((value >> 8) & 0xF) * 0x110000) | (((value >> 4) & 0xF) * 0x1100) | ((value & 0xF) * 0x11),
            6 => value,
            8 => value >> 8,
            _ => null,
        };
    }

    /// <summary>The width and height a PNG file's header names, or null when the bytes are no PNG.</summary>
    public static (int Width, int Height)? PngSize(ReadOnlySpan<byte> head)
    {
        if (head.Length < PngHeaderLength || !head[.._pngSignature.Length].SequenceEqual(_pngSignature))
        {
            return null;
        }
        var width = BinaryPrimitives.ReadInt32BigEndian(head[PngWidthOffset..]);
        var height = BinaryPrimitives.ReadInt32BigEndian(head[(PngWidthOffset + 4)..]);
        return width > 0 && height > 0 ? (width, height) : null;
    }

    /// <summary>The bytes <see cref="PngSize"/> reads.</summary>
    public static int PngHeadLength => PngHeaderLength;

    /// <summary>The display name of a clip's source: the catalog's name for an exe it holds, otherwise the
    /// exe's name without its extension, otherwise the source as recorded.</summary>
    public static string? SourceName(string? source, IEnumerable<AppEntry>? entries)
    {
        if (string.IsNullOrEmpty(source))
        {
            return null;
        }
        if (ClipboardScope.AppIdForExe(source, entries) is { } id && entries!.FirstOrDefault(e => e.Id == id) is { Name.Length: > 0 } entry)
        {
            return entry.Name;
        }
        return source.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? source[..^4] : source;
    }

    /// <summary>Whether the text is a single web address.</summary>
    public static bool IsLink(string trimmed) =>
        trimmed.Length > 0
        && !trimmed.Any(char.IsWhiteSpace)
        && (trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase) || trimmed.StartsWith("http://", StringComparison.OrdinalIgnoreCase));

    /// <summary>Whether the text reads as code rather than prose.</summary>
    public static bool IsCode(string trimmed) =>
        _codeStarts.Any(s => trimmed.StartsWith(s, StringComparison.Ordinal))
        || _codeMarks.Any(m => trimmed.Contains(m, StringComparison.Ordinal));

    private static ClipPreview TextPreview(string text)
    {
        var trimmed = text.Trim();
        if (ParseHexColor(trimmed) is { } rgb)
        {
            var hex = trimmed.ToUpperInvariant();
            var values = $"rgb({(rgb >> 16) & 0xFF}, {(rgb >> 8) & 0xFF}, {rgb & 0xFF})";
            return new ClipPreview(ClipPreviewBody.Color, $"{hex}\n{values}", rgb, null, "", "Color",
                $"{hex} · {values}", "", "", true);
        }
        var isLink = IsLink(trimmed);
        var isCode = !isLink && IsCode(trimmed);
        var lines = text.AsSpan().Count('\n') + 1;
        var host = isLink && Uri.TryCreate(trimmed, UriKind.Absolute, out var uri) ? uri.Host : "";
        return new ClipPreview(
            ClipPreviewBody.Text,
            Truncated(text),
            0,
            null,
            "",
            isLink ? "Link" : isCode ? "Code" : "Plain Text",
            $"{Count(Characters(text), "char")} · {Count(lines, "line")}",
            "",
            host,
            isLink || isCode);
    }

    // A clip whose file is gone or is no PNG has no picture to draw, so the canvas says so, as the Mac app's does.
    private static ClipPreview ImagePreview(Clip clip, ClipFacts facts) =>
        clip.ImagePath is { } path && facts.Pixels is { } size
            ? new ClipPreview(ClipPreviewBody.Image, "", 0, path, "", "Image", $"{size.Width} × {size.Height} px", "", "", false)
            {
                ImagePixels = size,
            }
            : new ClipPreview(ClipPreviewBody.Text, "Image preview unavailable", 0, null, "", "Image", "Unavailable", "", "", false);

    private static ClipPreview FilesPreview(Clip clip, ClipFacts facts)
    {
        var paths = clip.FilePaths.Count > 0
            ? clip.FilePaths
            : clip.Text.Split('\n', StringSplitOptions.RemoveEmptyEntries);
        var shown = string.Join('\n', paths.Select(p => Shortened(p, facts.HomeFolder)));
        return new ClipPreview(ClipPreviewBody.Files, Truncated(shown), 0, null, "", "Files",
            Count(paths.Count, "file"), "", "", true);
    }

    // Graphemes are walked only as far as the canvas shows; past it the rest counts by UTF-16 unit, so a clip of
    // megabytes costs one length read and not a walk of every grapheme.
    private static int Characters(string text)
    {
        var head = text.AsSpan(0, CutAt(text));
        var count = 0;
        for (var at = 0; at < head.Length; at += StringInfo.GetNextTextElementLength(head[at..]))
        {
            count++;
        }
        return count + (text.Length - head.Length);
    }

    private static string Shortened(string path, string home) =>
        home.Length > 0 && path.StartsWith(home, StringComparison.OrdinalIgnoreCase)
        && (path.Length == home.Length || path[home.Length] is '\\' or '/')
            ? "~" + path[home.Length..]
            : path;

    private static string Truncated(string text) =>
        text.Length <= MaxPreviewCharacters ? text : text[..CutAt(text)] + "\n\n…";

    // Where the canvas cuts a long text: never between the halves of a surrogate pair, so the cut leaves valid text.
    private static int CutAt(string text) =>
        text.Length <= MaxPreviewCharacters ? text.Length
        : char.IsHighSurrogate(text[MaxPreviewCharacters - 1]) ? MaxPreviewCharacters - 1
        : MaxPreviewCharacters;

    private static string Count(int count, string unit) =>
        count == 1 ? $"1 {unit}" : $"{count.ToString(CultureInfo.InvariantCulture)} {unit}s";
}
