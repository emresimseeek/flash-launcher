using System.Text;
using Flash.Kit.Apps;
using Flash.Kit.Clipboard;
using Flash.Kit.Paste;

namespace Flash.Kit.Display;

/// <summary>How a Paste Script read of the clipboard ended.</summary>
public enum ScriptRead
{
    /// <summary>Plain text was read.</summary>
    Loaded,
    /// <summary>The item carries a "do not record" mark (Flash's own included): it was never read.</summary>
    Concealed,
    /// <summary>The item came from an app the user excluded from clipboard history.</summary>
    Ignored,
    /// <summary>No text, only blank text, or more text than a clip may hold.</summary>
    NoText,
    /// <summary>The clipboard could not be opened or kept moving.</summary>
    Busy,
}

/// <summary>
/// Reads the script for Paste Script on the clipboard thread with the watcher's skip rules, so an item a
/// password manager or Flash's own concealed copy marked private is never read, let alone shown in large
/// type on a HUD meant for screen sharing. The answer comes back on the clipboard thread. The item's source
/// is the one the watcher read when the item arrived (<c>seen</c>); only an item the watcher
/// never saw is attributed by a live read.
/// </summary>
public sealed class TeleprompterClipboard(IClipboardIo io, Func<ClipFormats> ids, OwnWrites own, ISourceApp source, Func<(uint Sequence, string? Identity)> seen, IUiTimers timers)
{
    /// <summary>The line when a marked item was refused, the Mac's words.</summary>
    public const string ConcealedText = "Clipboard item is concealed and was not loaded";
    /// <summary>The line when the item came from an ignored app.</summary>
    public const string IgnoredText = "Clipboard item is from an ignored app and was not loaded";
    /// <summary>The line when there was no text, the Mac's words.</summary>
    public const string NoTextText = "Clipboard has no text to load";
    /// <summary>The line when the clipboard stayed busy.</summary>
    public const string BusyText = "Flash could not read the clipboard: it is busy";

    private const int OpenTries = 5;
    private static readonly TimeSpan _openGap = TimeSpan.FromMilliseconds(5);
    // How many times the read starts over when the content moved while the clipboard was being opened.
    private const int Rounds = 2;

    /// <summary>The status line for a read that loaded nothing; null for a load.</summary>
    public static string? Line(ScriptRead read) => read switch
    {
        ScriptRead.Concealed => ConcealedText,
        ScriptRead.Ignored => IgnoredText,
        ScriptRead.NoText => NoTextText,
        ScriptRead.Busy => BusyText,
        _ => null,
    };

    /// <summary>Reads the clipboard's text unless a skip rule refuses it; <paramref name="done"/> gets the
    /// outcome and the text only for <see cref="ScriptRead.Loaded"/>.</summary>
    public void Read(IReadOnlySet<string> ignored, Action<ScriptRead, string?> done) => Attempt(ignored, Rounds, done);

    private void Attempt(IReadOnlySet<string> ignored, int rounds, Action<ScriptRead, string?> done)
    {
        var sequence = io.Sequence();
        if (sequence == 0)
        {
            done(ScriptRead.Busy, null);
            return;
        }
        // Rule order as the watcher's: own writes and markers need no open, so a marked item is never read.
        if (SkipRules.BeforeOpen(io, ids(), own, sequence) != SkipReason.None)
        {
            done(ScriptRead.Concealed, null);
            return;
        }
        Open(OpenTries, () => ReadOpen(ignored, sequence, rounds, done), () => done(ScriptRead.Busy, null));
    }

    private void Open(int tries, Action opened, Action failed)
    {
        if (io.Open())
        {
            opened();
            return;
        }
        if (tries > 1)
        {
            _ = timers.Once(_openGap, () => Open(tries - 1, opened, failed));
            return;
        }
        failed();
    }

    private void ReadOpen(IReadOnlySet<string> ignored, uint checkedSequence, int rounds, Action<ScriptRead, string?> done)
    {
        if (io.Sequence() != checkedSequence)
        {
            // The marker checks belong to what was there before the open: every check runs again on the new item.
            io.Close();
            if (rounds > 0)
            {
                Attempt(ignored, rounds - 1, done);
            }
            else
            {
                done(ScriptRead.Busy, null);
            }
            return;
        }
        ScriptRead result;
        string? text = null;
        try
        {
            result = Decide(ignored, out text);
        }
        finally
        {
            io.Close();
        }
        done(result, text);
    }

    private ScriptRead Decide(IReadOnlySet<string> ignored, out string? text)
    {
        text = null;
        if (SkipRules.History(io, ids()) != SkipReason.None)
        {
            return ScriptRead.Concealed;
        }
        var (seenSequence, seenIdentity) = seen();
        var sequence = io.Sequence();
        var identity = seenSequence != 0 && seenSequence == sequence ? seenIdentity : source.Identity();
        if (SkipRules.Source(identity, ignored) != SkipReason.None)
        {
            return ScriptRead.Ignored;
        }
        if (!io.Has(StandardFormats.UnicodeText))
        {
            return ScriptRead.NoText;
        }
        // Two more bytes than the cap for the terminating NUL of a text exactly at the cap.
        if (io.Read(StandardFormats.UnicodeText, ClipboardWatcher.MaxText + 2, out var data) != FormatRead.Read)
        {
            return ScriptRead.NoText;
        }
        var read = Encoding.Unicode.GetString(data);
        var end = read.IndexOf('\0', StringComparison.Ordinal);
        if (end >= 0)
        {
            read = read[..end];
        }
        if (string.IsNullOrWhiteSpace(read))
        {
            return ScriptRead.NoText;
        }
        text = read;
        return ScriptRead.Loaded;
    }
}
