using System.Text;
using Flash.Kit.Support;

namespace Flash.Kit.Paste;

/// <summary>
/// The selection copy fallback (<c>text.copy_fallback</c>): when an app does not share its selection through UI
/// Automation, Flash saves the clipboard, sends Ctrl+C once the user's modifiers are up, reads the text the app
/// copied and puts the saved clipboard back. While the copy is in flight every clipboard change counts as Flash's
/// own, so the history never keeps it. The text is the user's and is never logged.
/// </summary>
public sealed partial class PasteService
{
    /// <summary>How long the app in front may take to put its copy on the clipboard.</summary>
    public static readonly TimeSpan CopyLimit = TimeSpan.FromMilliseconds(400);

    // Ctrl+C as the copy fallback sends it.
    private const ushort KeyC = 0x43;

    // The longest selection read back: the AI prompt takes far less, and a huge copy is never held.
    private const long MaxCopyBytes = 1L << 20;

    /// <summary>Copies the selection of the app in front with Ctrl+C and gives the clipboard back; the text, or
    /// null when nothing was copied (no app in front, an elevated one, nothing selected, a busy clipboard).</summary>
    public void CopySelection(Action<string?> done)
    {
        if (_pending)
        {
            // A paste's own restore is still due; a second save now would keep Flash's text instead of the user's.
            done(null);
            return;
        }
        checkNow();
        OpenThen(WriteTries, _writeGap, () =>
        {
            ClipboardSnapshot? save;
            CannotSave reason;
            try
            {
                save = ClipboardSnapshot.Take(io, Ids, clock, out reason);
            }
            finally
            {
                io.Close();
            }
            if (save is null && reason != CannotSave.None)
            {
                // A clipboard that cannot be given back is never touched.
                AppLog.Info($"copy fallback skipped reason={reason}");
                done(null);
                return;
            }
            var before = io.Sequence();
            Own.Guarding = true;
            WaitHeld(held =>
            {
                if (front.Front() != FrontKind.App || front.Integrity() != TargetIntegrity.Medium)
                {
                    Own.Guarding = false;
                    done(null);
                    return;
                }
                var strokes = new List<KeyStroke>(held.Count + 4);
                strokes.AddRange(held.Select(vk => new KeyStroke(vk, Up: true)));
                strokes.AddRange([new(VirtualKeys.Control, false), new(KeyC, false), new(KeyC, true), new(VirtualKeys.Control, true)]);
                if (input.Send(strokes) < strokes.Count)
                {
                    Own.Guarding = false;
                    done(null);
                    return;
                }
                WaitCopy(before, clock(), save, done);
            });
        }, () => done(null));
    }

    private void WaitCopy(uint before, TimeSpan started, ClipboardSnapshot? save, Action<string?> done)
    {
        if (io.Sequence() == before)
        {
            if (clock() - started < CopyLimit)
            {
                _ = timers.Once(ModifierPoll, () => WaitCopy(before, started, save, done));
                return;
            }
            // Nothing was selected: the clipboard never changed, so there is nothing to give back.
            Own.Guarding = false;
            done(null);
            return;
        }
        OpenThen(RestoreTries, _restoreGap, () =>
        {
            string? text = null;
            try
            {
                if (io.Read(StandardFormats.UnicodeText, MaxCopyBytes, out var bytes) == FormatRead.Read)
                {
                    text = Encoding.Unicode.GetString(bytes).TrimEnd('\0');
                }
                GiveBack(save);
            }
            finally
            {
                io.Close();
            }
            Own.RestoreSeq = io.Sequence();
            // A concealed copy given back keeps its clear: it is followed to its new sequence number.
            _saveFrom = before;
            ConcealedRestored(Own.RestoreSeq, expired: false);
            Own.Guarding = false;
            done(string.IsNullOrWhiteSpace(text) ? null : text);
        }, () =>
        {
            Own.Guarding = false;
            done(null);
        });
    }

    // The clipboard as it was: the saved formats marked as Flash's own (already in history), or empty again.
    private void GiveBack(ClipboardSnapshot? save)
    {
        if (!io.Empty() || save is null)
        {
            return;
        }
        var ids = Ids;
        foreach (var f in save.Formats)
        {
            _ = io.Put(f.Format, f.Data);
        }
        if (save.Formats.Count == 0)
        {
            return;
        }
        if (!save.Formats.Any(f => f.Format == ids.Own))
        {
            _ = io.Put(ids.Own, ClipFormats.Dword(1));
        }
        if (!save.Formats.Any(f => f.Format == ids.Exclude))
        {
            _ = io.Put(ids.Exclude, ClipFormats.Dword(1));
        }
    }
}
