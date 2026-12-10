using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Quick Camera Mirror Pre-Meeting HUD wiring and immediate camera teardown on shutdown.</summary>
public partial class App
{
    private CameraMirrorController? _cameraMirror;

    private void AppendCameraMirrorActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(CameraMirrorAction.CreateRowActions());
    }

    private bool TryRunCameraMirrorShortcut(Shortcut shortcut)
    {
        if (CameraMirrorAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunCameraMirrorAction(CameraMirrorActionKind.ToggleHud);
        return true;
    }

    private bool TryRunCameraMirrorAction(RowAction action)
    {
        if (CameraMirrorAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunCameraMirrorAction(kind);
        return true;
    }

    private void RunCameraMirrorAction(CameraMirrorActionKind kind)
    {
        _cameraMirror ??= new CameraMirrorController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case CameraMirrorActionKind.ToggleHud:
                _cameraMirror.ToggleHud();
                break;
            case CameraMirrorActionKind.ToggleMirror:
                _cameraMirror.ToggleMirror();
                break;
            case CameraMirrorActionKind.CycleShape:
                _cameraMirror.CycleShape();
                break;
            case CameraMirrorActionKind.ToggleRingLight:
                _cameraMirror.ToggleRingLight();
                break;
        }
    }

    private void ApplyCameraMirrorAppearance(string? appearance) =>
        _cameraMirror?.ApplyAppearance(appearance);

    private void DisposeCameraMirror()
    {
        _cameraMirror?.Dispose();
        _cameraMirror = null;
    }
}
