using System.Globalization;
using System.Text.RegularExpressions;
using Flash.Core;

namespace Flash.Kit.Files;

/// <summary>Where file search stands, for the Files page and the tray: the index line, the watch line
/// and the fast-indexing line. Fed from the UI thread; <see cref="Changed"/> tells the page to redraw.</summary>
public sealed partial class FilesStatus
{
    /// <summary>The fast-search helper line while no such helper exists on this PC.</summary>
    public const string HelperNotInstalled = "Fast file search helper: not installed";

    /// <summary>The watch line when every folder is followed.</summary>
    public const string Following = "Flash follows changes as they happen";

    /// <summary>The watch line while a root's drive is away.</summary>
    public const string DriveAway = "Drive not connected: its files return when it is back";

    private string? _errorLine;

    /// <summary>Raised after any change of a line.</summary>
    public event Action? Changed;

    /// <summary>The last status the core reported, or null before the first.</summary>
    public IndexStatus? Index { get; private set; }

    /// <summary>Whether the watch path runs; false while nothing follows changes.</summary>
    public bool Watching { get; private set; }

    /// <summary>Folders that are indexed but not followed between starts and wakes.</summary>
    public int Unwatched { get; private set; }

    /// <summary>Roots whose drive is not connected.</summary>
    public int Unreachable { get; private set; }

    /// <summary>The file status line: an error first, then scanning, refreshing, cap, or ready count.</summary>
    public string IndexLine => _errorLine ?? Index switch
    {
        null => "Getting your files ready",
        { State: IndexState.Loading } => "Getting your files ready",
        { State: IndexState.Scanning } s => $"Scanning folders… {Count(s.Scanned)} files so far",
        { IsStale: true } => "Refreshing your files",
        { IsTruncated: true } => "Showing the first 16 million files",
        { State: IndexState.Empty } => "No files ready to search yet",
        var s => $"{Count(s.Value.Entries)} files ready to search",
    };

    /// <summary>The watch line, or null while nothing follows changes.</summary>
    public string? WatchLine => !Watching && Unreachable == 0 ? null
        : Unwatched > 0 ? $"Flash checks {Count((ulong)Unwatched)} folders for changes only when it starts or wakes"
        : Unreachable > 0 ? DriveAway
        : Following;

    /// <summary>The fast-indexing line.</summary>
    public string HelperLine => HelperNotInstalled;

    /// <summary>A status from the core's progress or a read.</summary>
    public void OnProgress(IndexStatus status)
    {
        Index = status;
        // A scan that ran again clears the line of the failed one.
        if (status.State == IndexState.Scanning)
        {
            _errorLine = null;
        }
        Changed?.Invoke();
    }

    /// <summary>A core error about the index; other errors are not this page's.</summary>
    public bool OnError(FlashException error)
    {
        var line = LineFor(error);
        if (line is null)
        {
            return false;
        }
        _errorLine = line;
        Changed?.Invoke();
        return true;
    }

    /// <summary>The watch path's state.</summary>
    public void OnWatch(bool watching, int unwatched, int unreachable = 0)
    {
        Watching = watching;
        Unwatched = unwatched;
        Unreachable = unreachable;
        Changed?.Invoke();
    }

    /// <summary>The user-facing line for a core error about the index, or null for any other error.</summary>
    public static string? LineFor(FlashException error)
    {
        var number = ErrorNumber(error);
        if (error.Message.Contains("opening the file index", StringComparison.Ordinal))
        {
            return $"File search is off: Flash could not open your file list (error {number})";
        }
        if (error.Message.Contains("scanning folders", StringComparison.Ordinal))
        {
            return $"Flash could not finish scanning your folders (error {number})";
        }
        return null;
    }

    /// <summary>The OS error number in an error's details, else the error kind's number; the details
    /// themselves are never shown or logged.</summary>
    public static int ErrorNumber(FlashException error) =>
        OsError().Match(error.Details) is { Success: true } m && int.TryParse(m.Groups[1].ValueSpan, NumberStyles.None, CultureInfo.InvariantCulture, out var n)
            ? n
            : (int)error.Kind;

    [GeneratedRegex(@"os error (\d+)")]
    private static partial Regex OsError();

    private static string Count(ulong n) => n.ToString("N0", CultureInfo.CurrentCulture);
}
