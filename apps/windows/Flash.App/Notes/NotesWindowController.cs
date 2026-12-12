using Flash.App.Settings;
using Flash.Kit.Apps;
using Flash.Kit.Notes;
using Flash.Kit.Support;

namespace Flash.App.Notes;

/// <summary>
/// Owns the floating Notes &amp; Tasks window on demand: no window or model exists until it opens, and a close
/// lets go of both. Only the Always on Top choice and the window's frame (kept in <paramref name="frames"/>) outlive
/// a close, as on the Mac.
/// </summary>
internal sealed partial class NotesWindowController(Flash.Core.Core core, IUiTimers timers, Func<string?> appearance, IKeyValueStore frames) : IDisposable
{
    private NotesWindowModel? _model;
    private NotesWindow? _window;
    private bool _isAlwaysOnTop = true;
    private bool _disposed;

    /// <summary>Opens or brings forward the window, routed to <paramref name="target"/> (a note id, <c>new</c>,
    /// <c>tab:tasks</c>, <c>task:&lt;id&gt;</c> or empty).</summary>
    public void Show(string target)
    {
        if (_disposed)
        {
            return;
        }
        var model = _model ??= CreateModel();
        model.Reload();
        model.ApplyOpenTarget(target);
        var window = _window ??= CreateWindow(model);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        window.FocusInitial();
        AppLog.Info($"notes window open tab={model.ActiveTab}");
    }

    /// <summary>Opens the window on today's note, creating it when missing (<c>notes.daily</c>).</summary>
    public void ShowDailyNote()
    {
        Show("");
        _model?.OpenOrCreateDailyNote();
        _window?.FocusInitial();
    }

    /// <summary>Re-reads <c>[notes]</c> after the section changed (a Settings toggle or a hand edit).</summary>
    public void SettingsChanged() => _model?.ReloadSettings();

    /// <summary>Re-reads notes and tasks after the core reported a change.</summary>
    public void HandleNotesChanged() => _model?.Reload();

    /// <summary>Applies the appearance setting to an open window.</summary>
    public void ApplyAppearance(string? value) => _window?.ApplyAppearance(value);

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        var (window, model) = (_window, _model);
        _window = null;
        _model = null;
        try
        {
            model?.FlushAutosave();
        }
        finally
        {
            window?.ForceClose();
        }
    }

    private NotesWindowModel CreateModel()
    {
        var model = new NotesWindowModel(new NotesWindowDeps(
            new CoreNotes(core),
            timers,
            () => DateTime.Now,
            (name, markdown) => _window is { } window ? window.SaveMarkdownAsync(name, markdown) : Task.FromResult(false),
            new CoreNotesSettings(core)));
        model.ReloadSettings();
        model.HideWhenSharingChanged += hide => _window?.ApplySharing(hide);
        model.SetAlwaysOnTop(_isAlwaysOnTop);
        model.AlwaysOnTopChanged += isOn => _isAlwaysOnTop = isOn;
        return model;
    }

    private NotesWindow CreateWindow(NotesWindowModel model)
    {
        var window = new NotesWindow(model, appearance(), frames);
        _ = window.ApplySharing(model.HideWhenSharing);
        window.Dismissed += () =>
        {
            _window = null;
            _model = null;
        };
        return window;
    }
}
