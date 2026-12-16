using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>The clipboard watcher: updates on the clipboard thread, copies to the core on the capture worker.</summary>
public partial class App
{
    private ClipboardWatcher? _watcher;
    private WorkerThread? _capture;
    private volatile WatcherState _clipState = WatcherState.NotStarted;
    private volatile int _clipError;

    // After the paste service, on the same thread: the watcher skips the paste service's own writes.
    private void StartWatcher(Win32ClipboardIo io)
    {
        if (_paste is not { } paste || _clipboard is not { } clipboard)
        {
            return;
        }
        _capture = new WorkerThread("capture");
        var processor = new CaptureProcessor((content, source) => _core?.ClipboardChanged(content, source), _timing.Line);
        var capture = _capture;
        var queue = new CaptureQueue(run =>
        {
            if (!capture.Post(run))
            {
                AppLog.Info("capture dropped: the worker stopped");
            }
        }, processor.Process);
        var watcher = new ClipboardWatcher(io, () => paste.Ids, paste.Own, new SourceIdentity(new SourceAppResolver()), clipboard, queue.Submit);
        _watcher = watcher;
        var ignored = IgnoredApps();
        var off = Program.Switches.WatchersOff && _timing.IsOn;
        var ui = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _ = clipboard.Post(() =>
        {
            watcher.SetIgnored(ignored);
            if (off)
            {
                watcher.SwitchedOff();
            }
            else if (clipboard.StartListener() is var error and not 0)
            {
                watcher.Failed(error);
                AppLog.Error($"clipboard listener not added error={error}");
            }
            else if (watcher.Start() == WatcherState.On)
            {
                clipboard.Updated = watcher.OnUpdate;
            }
            _clipState = watcher.State;
            _clipError = watcher.Error;
            _ = ui.TryEnqueue(() =>
            {
                _model.ClipboardError = watcher.State is WatcherState.ListenerFailed or WatcherState.NoAccess
                    ? ClipboardScope.OffLine(watcher.State, watcher.Error)
                    : null;
                _window?.StatusChanged();
            });
        });
    }

    private IReadOnlyList<string> IgnoredApps() =>
        ReadSetting("clipboard.ignored_apps") is { } value && Toml.StringArray(value) is { } list ? list : [];

    private void OnClipboardSettingsChanged()
    {
        var ignored = IgnoredApps();
        _ = _clipboard?.Post(() => _watcher?.SetIgnored(ignored));
    }

    // Queued behind any update already waiting, so the capture it runs is the newest copy.
    private void CheckClipboardNow() => _ = _clipboard?.Post(() => _watcher?.CheckNow());

    private string ClipboardStateLine() => ClipboardScope.StateLine(_clipState, _clipError);

    // The clipboard watcher's off reason, or null while watching normally.
    internal string? ClipboardOffLine() => ClipboardScope.OffLine(_clipState, _clipError);

    // The active scope's line with no rows: scope-accurate instead of always naming clipboard history.
    internal string ScopeEmptyLine() =>
        Flash.Kit.Launcher.ScopeEmptyStates.Line(
            _session?.Scope ?? Flash.Core.SearchScope.Clipboard,
            ClipboardOffLine(),
            _session?.Text ?? "",
            _session?.PluginTitle ?? "",
            _session?.PluginId ?? "");

    // A clip row's icon: its stored thumbnail, or the app it came from.
    private string? RowIconFile(string key)
    {
        if (key.StartsWith(Flash.Kit.Icons.FaviconCache.KeyPrefix, StringComparison.Ordinal))
        {
            return _favicons?.FileFor(key[Flash.Kit.Icons.FaviconCache.KeyPrefix.Length..]);
        }
        if (ClipboardScope.IsThumbnailKey(key))
        {
            var path = Path.Combine(_paths.Data, key.Replace('/', Path.DirectorySeparatorChar));
            return File.Exists(path) ? path : null;
        }
        if (_iconFiles.GetValueOrDefault(key) is { } file)
        {
            return file;
        }
        return ClipboardScope.AppIdForExe(key, _catalog?.Entries) is { } id ? _iconFiles.GetValueOrDefault(id) : null;
    }

    private void StopCapture()
    {
        _capture?.Dispose();
        _capture = null;
    }

    // The clipboard inspector reads a clip off the UI thread (each core call takes its own lease), names its source
    // from the catalog on the UI thread, resolves its source app icon, and pins an image the way the actions panel's Pin to Screen does.
    private ClipInspectorSource ClipInspector(Flash.Core.Core core) => new(
        core.Clip,
        source => ClipPreviews.SourceName(source, _catalog?.Entries),
        source => string.IsNullOrEmpty(source) ? null : RowIconFile(source),
        PinImageFile);

    private void PinImageFile(string path)
    {
        ((IActionHost)this).HideForAction();
        _ = PinOverlays().PinImageFile(path);
    }
}
