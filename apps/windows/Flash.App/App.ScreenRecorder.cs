using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Quick Animated GIF Screen Recorder HUD host wiring and shutdown cleanup.</summary>
public partial class App
{
    private ScreenRecorderController? _screenRecorder;

    private void AppendScreenRecorderActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(ScreenRecorderAction.CreateRowActions());
    }

    private bool TryRunScreenRecorderShortcut(Shortcut shortcut)
    {
        if (ScreenRecorderAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunScreenRecorderAction(ScreenRecorderActionKind.ToggleHud);
        return true;
    }

    private bool TryRunScreenRecorderAction(RowAction action)
    {
        if (ScreenRecorderAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunScreenRecorderAction(kind);
        return true;
    }

    private void RunScreenRecorderAction(ScreenRecorderActionKind kind)
    {
        _screenRecorder ??= new ScreenRecorderController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case ScreenRecorderActionKind.ToggleHud:
                _screenRecorder.ToggleHud();
                break;
            case ScreenRecorderActionKind.ToggleRecording:
                _screenRecorder.ToggleRecording();
                break;
        }
    }

    private void OnScreenRecorderSessionLocked() =>
        _screenRecorder?.OnSessionLocked();

    private void ApplyScreenRecorderAppearance(string? appearance) =>
        _screenRecorder?.ApplyAppearance(appearance);

    private void DisposeScreenRecorder()
    {
        _screenRecorder?.Dispose();
        _screenRecorder = null;
    }
}
