using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Screen Color Loupe and Live WCAG Contrast Checker wiring and shutdown cleanup.</summary>
public partial class App
{
    private Win32ColorLoupeOverlay? _colorLoupe;
    private CopiedColorHudModel? _copiedColor;
    private CopiedColorHudWindow? _copiedColorWindow;

    private void AppendColorLoupeActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(ColorLoupeAction.CreateRowActions());
    }

    private bool TryRunColorLoupeShortcut(Shortcut shortcut)
    {
        var toggle = ColorLoupeAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunColorLoupeAction(ColorLoupeActionKind.Toggle);
        return true;
    }

    private bool TryRunColorLoupeAction(RowAction action)
    {
        if (ColorLoupeAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunColorLoupeAction(kind);
        return true;
    }

    private void RunColorLoupeAction(ColorLoupeActionKind kind)
    {
        _colorLoupe ??= new Win32ColorLoupeOverlay(
            CopyPickedColor,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case ColorLoupeActionKind.Toggle:
                _ = _colorLoupe.Toggle();
                break;
            case ColorLoupeActionKind.CycleFormat:
                _ = _colorLoupe.CycleFormat();
                break;
            case ColorLoupeActionKind.SwapPinned:
                _colorLoupe.SwapPinned();
                break;
        }
        ((IActionHost)this).SetActionStatus(_colorLoupe.Summary);
    }

    private void CopyPickedColor(string text, RgbColor color) =>
        ((IActionPerformers)this).CopyText(text, failure =>
        {
            // Only a colour that reached the clipboard is confirmed; a failure keeps its status line.
            if (failure is null)
            {
                ShowCopiedColor(color, text);
            }
        });

    private void ShowCopiedColor(RgbColor color, string text)
    {
        if (_timers is null)
        {
            return;
        }
        if (_copiedColor is null)
        {
            _copiedColor = new CopiedColorHudModel(_timers);
            _copiedColor.Changed += SyncCopiedColorHud;
        }
        _copiedColor.Show(color, text);
    }

    private void SyncCopiedColorHud()
    {
        if (_copiedColor is not { } model)
        {
            return;
        }
        if (!model.IsShown)
        {
            _copiedColorWindow?.Conceal();
            return;
        }
        _copiedColorWindow ??= new CopiedColorHudWindow(Appearance());
        _copiedColorWindow.Present(model);
    }

    private void DisposeColorLoupe()
    {
        _colorLoupe?.Dispose();
        _colorLoupe = null;
        _copiedColor?.Dismiss();
        _copiedColorWindow?.ForceClose();
        _copiedColorWindow = null;
    }
}
