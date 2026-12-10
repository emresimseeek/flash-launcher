using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>Copies and pastes: the UI thread hands each job to the clipboard thread and gets its line back.</summary>
public partial class App
{
    private ClipboardThread? _clipboard;
    private PasteService? _paste;
    private Flash.Kit.Clipboard.CaptureFormats? _clipFormats;

    // The clipboard thread exists before any action can paste; its window owns Flash's writes.
    private void StartClipboard()
    {
        _clipboard = new ClipboardThread();
        if (_clipboard.Handle.IsNull)
        {
            AppLog.Error($"clipboard thread not started error={_clipboard.StartError}");
            return;
        }
        var stopwatch = System.Diagnostics.Stopwatch.StartNew();
        var io = new Win32ClipboardIo(() => _clipboard.Handle);
        // Every injection is announced to the key lane, so the key thread can tell Flash's keys apart.
        _paste = new PasteService(io, new Flash.Kit.Keys.LaneInjector(new SendInputInjector(), _lane), new ForegroundProbe(), _clipboard, () => stopwatch.Elapsed, () => _watcher?.CheckNow(), _timing.Line);
        var paste = _paste;
        _scriptClipboard = new Flash.Kit.Display.TeleprompterClipboard(io, () => paste.Ids, paste.Own,
            new Flash.Kit.Clipboard.SourceIdentity(new SourceAppResolver()), () => _watcher?.LastSource ?? default, _clipboard);
        _ = _clipboard.Post(() => _clipFormats = Flash.Kit.Clipboard.CaptureFormats.Register(io));
        StartWatcher(io);
    }

    // Runs on the clipboard thread; the line comes back to the UI thread.
    private void OnClipboard(Action<PasteService, Action<string?>> job, Action<string?> done)
    {
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        void Back(string? line)
        {
            if (!queue.TryEnqueue(() => done(line)))
            {
                AppLog.Warn("paste result dropped: the app is quitting");
            }
        }
        if (_paste is not { } paste || _clipboard?.Post(() => job(paste, Back)) != true)
        {
            done(PasteService.BusyText);
        }
    }

    void IActionPerformers.CopyText(string text, Action<string?> done) =>
        OnClipboard((p, back) => p.Copy(new[] { ClipData.UnicodeText(text) }, back), done);

    void IActionPerformers.CopyConcealed(string text, Action<string?> done) =>
        OnClipboard((p, back) => p.CopyConcealed(text, back), done);

    void IActionPerformers.PasteText(string text, Action<string?> done) =>
        OnClipboard((p, back) => p.PasteTemporary(text, back), done);

    void IActionPerformers.PasteCalcResult(string text, Action<string?> done) =>
        OnClipboard((p, back) => p.PasteTemporary(text, back), done);

    void IActionPerformers.PasteClip(string id, Action<string?> done) => ClipJob(id, paste: true, done);

    void IActionPerformers.CopyClip(string id, Action<string?> done) => ClipJob(id, paste: false, done);

    private void CopyImageFile(string path)
    {
        if (!File.Exists(path))
        {
            return;
        }
        OnClipboard((p, back) =>
        {
            if (_clipFormats is { Png: not 0 } ids && path.EndsWith(".png", StringComparison.OrdinalIgnoreCase))
            {
                p.Copy(new SavedFormat[] { new(ids.Png, File.ReadAllBytes(path)) }, back);
            }
            else
            {
                p.Copy(new SavedFormat[] { ClipData.Files(new[] { path }) }, back);
            }
        }, _ => { });
    }

    private void ClipJob(string id, bool paste, Action<string?> done)
    {
        Clip clip;
        try
        {
            clip = _core!.Clip(id);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"clip not read kind={e.Kind}");
            done("That clip's file is gone");
            return;
        }
        OnClipboard((p, back) =>
        {
            if (ClipFormatsOf(clip) is not { } formats)
            {
                back("That clip's file is gone");
                return;
            }
            if (paste)
            {
                p.PasteFormats(formats, back);
            }
            else
            {
                p.Copy(formats, back);
            }
        }, done);
    }

    // Read on the clipboard thread: an image file can be large.
    private List<SavedFormat>? ClipFormatsOf(Clip clip)
    {
        switch (clip.Kind)
        {
            case ClipKind.Files:
                var paths = clip.FilePaths.Where(File.Exists).ToList();
                return paths.Count == 0 ? null : [ClipData.Files(paths)];
            case ClipKind.Image:
                if (clip.ImagePath is not { } image || !File.Exists(image) || _clipFormats is not { Png: not 0 } ids)
                {
                    return null;
                }
                return [new SavedFormat(ids.Png, File.ReadAllBytes(image))];
            default:
                return _clipFormats is { } formats
                    ? ClipData.Text(clip.Text, formats, SideFile(clip.HtmlPath), SideFile(clip.RtfPath))
                    : [ClipData.UnicodeText(clip.Text)];
        }
    }

    // A missing, unreadable or oversized side file only drops that format; the text still pastes.
    private static byte[]? SideFile(string? path)
    {
        try
        {
            return path is not null && new FileInfo(path) is { Exists: true, Length: <= ClipData.MaxSideBytes } ? File.ReadAllBytes(path) : null;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"clip side file not read type={e.GetType().Name}");
            return null;
        }
    }

    void IQuitSteps.StopClipboard()
    {
        if (_clipboard is null)
        {
            return;
        }
        // Queued jobs run first, so a restore still waiting runs after the last paste; the concealed clear
        // comes after it, since that restore may have put the secret back under a new sequence number.
        _ = _clipboard.Post(() =>
        {
            _paste?.FlushPendingRestore();
            _paste?.ClearConcealedOnQuit();
        });
        _clipboard.Dispose();
        StopCapture();
        _uia?.Dispose();
        _uia = null;
    }
}
