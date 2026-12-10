using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Scrolling Capture Stitcher HUD host wiring and shutdown cleanup.</summary>
public partial class App
{
    private ScrollStitcherController? _scrollStitcher;

    private void AppendScrollStitcherActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(ScrollStitcherAction.CreateRowActions());
    }

    private bool TryRunScrollStitcherShortcut(Shortcut shortcut)
    {
        if (ScrollStitcherAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunScrollStitcherAction(ScrollStitcherActionKind.ToggleHud);
        return true;
    }

    private bool TryRunScrollStitcherAction(RowAction action)
    {
        if (ScrollStitcherAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunScrollStitcherAction(kind);
        return true;
    }

    private void RunScrollStitcherAction(ScrollStitcherActionKind kind)
    {
        _scrollStitcher ??= new ScrollStitcherController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case ScrollStitcherActionKind.ToggleHud:
                _scrollStitcher.ToggleHud();
                break;
            case ScrollStitcherActionKind.PasteFromClipboard:
                _scrollStitcher.PasteFromClipboard();
                break;
        }
    }

    private void ApplyScrollStitcherAppearance(string? appearance) =>
        _scrollStitcher?.ApplyAppearance(appearance);

    private void DisposeScrollStitcher()
    {
        _scrollStitcher?.Dispose();
        _scrollStitcher = null;
    }
}
