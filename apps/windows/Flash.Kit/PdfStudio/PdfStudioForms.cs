using System.Globalization;

namespace Flash.Kit.PdfStudio;

/// <summary>One edit sent to the pdf-tools plugin: the tool row whose form runs it, and that form's values.</summary>
/// <param name="ToolId">The plugin row id, such as <c>pdf-rotate</c>.</param>
/// <param name="Values">The form's field values; an attachments field holds absolute paths, one per line.</param>
/// <param name="SavePick">The result page's action index that hands over the written file.</param>
/// <param name="Label">What the status line calls the edit while it runs.</param>
public sealed record PdfToolRequest(string ToolId, IReadOnlyDictionary<string, string> Values, uint SavePick, string Label);

/// <summary>New document metadata; a blank field keeps the value the document has.</summary>
/// <param name="Title">The title.</param>
/// <param name="Author">The author.</param>
/// <param name="Subject">The subject.</param>
/// <param name="Keywords">Comma-separated keywords.</param>
public sealed record PdfMetadataEdit(string Title, string Author, string Subject, string Keywords);

/// <summary>
/// The plugin forms behind each studio edit. Every edit reads the studio's working copy and writes one fixed
/// output name, so the plugin's data folder holds one file per kind of output however many edits are made.
/// </summary>
public static class PdfStudioForms
{
    /// <summary>The working copy's file name; the text extract is named after it.</summary>
    public const string WorkName = "flash-studio-work.pdf";

    /// <summary>The output name of every page edit.</summary>
    public const string OutputName = "flash-studio-out.pdf";

    /// <summary>The output name of an extracted page range, which is saved rather than shown.</summary>
    public const string ExtractName = "flash-studio-extract.pdf";

    /// <summary>The most files the merge form takes at once.</summary>
    public const int MaxMergeFiles = 10;

    /// <summary>The current page turned a quarter clockwise or counter-clockwise.</summary>
    public static PdfToolRequest Rotate(string workPath, int page, bool isClockwise) => new(
        "pdf-rotate",
        new Dictionary<string, string>
        {
            ["file"] = workPath,
            ["angle"] = isClockwise ? "90" : "270",
            ["pages"] = Page(page),
            ["filename"] = OutputName,
        },
        0,
        "Rotating page…");

    /// <summary>A text stamp over the pages <paramref name="pages"/> selects, or every page when it is blank.</summary>
    public static PdfToolRequest Stamp(string workPath, string text, string pages) => new(
        "pdf-stamp",
        new Dictionary<string, string>
        {
            ["file"] = workPath,
            ["text"] = text,
            ["pages"] = pages.Trim(),
            ["filename"] = OutputName,
        },
        0,
        "Stamping…");

    /// <summary>New metadata.</summary>
    public static PdfToolRequest Metadata(string workPath, PdfMetadataEdit edit) => new(
        "pdf-metadata",
        new Dictionary<string, string>
        {
            ["file"] = workPath,
            ["title"] = edit.Title.Trim(),
            ["author"] = edit.Author.Trim(),
            ["subject"] = edit.Subject.Trim(),
            ["keywords"] = edit.Keywords.Trim(),
            ["filename"] = OutputName,
        },
        0,
        "Updating metadata…");

    /// <summary>A new page order (delete, duplicate or move), built by the range extract.</summary>
    public static PdfToolRequest Reorder(string workPath, PdfPageEdit edit, string label) => Range(workPath, edit.Spec, OutputName, label);

    /// <summary>The pages <paramref name="spec"/> selects, as a new PDF to save.</summary>
    public static PdfToolRequest Extract(string workPath, string spec) => Range(workPath, spec, ExtractName, "Extracting pages…");

    /// <summary>The files joined in order into one PDF.</summary>
    public static PdfToolRequest Merge(IReadOnlyList<string> paths) => new(
        "pdf-merge",
        new Dictionary<string, string>
        {
            ["files"] = string.Join('\n', paths),
            ["filename"] = OutputName,
        },
        0,
        "Merging…");

    /// <summary>The text of every page, saved as a text file headed by page markers.</summary>
    public static PdfToolRequest Text(string workPath) => new(
        "pdf-text",
        new Dictionary<string, string>
        {
            ["file"] = workPath,
            ["pages"] = "",
        },
        // The text result offers its copy first and the file second.
        1,
        "Reading text…");

    private static PdfToolRequest Range(string workPath, string spec, string output, string label) => new(
        "pdf-split",
        new Dictionary<string, string>
        {
            ["file"] = workPath,
            ["mode"] = "range",
            ["pages"] = spec,
            ["filename"] = output,
        },
        0,
        label);

    private static string Page(int page) => page.ToString(CultureInfo.InvariantCulture);
}
