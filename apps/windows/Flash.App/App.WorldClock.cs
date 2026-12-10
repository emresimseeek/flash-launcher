using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Floating World Clock &amp; Team Timezone Scrubber Strip HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private WorldClockController? _worldClock;

    private void AppendWorldClockActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(WorldClockAction.CreateRowActions());
    }

    private bool TryRunWorldClockShortcut(Shortcut shortcut)
    {
        var toggle = WorldClockAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunWorldClockAction(WorldClockActionKind.ToggleStrip);
        return true;
    }

    private bool TryRunWorldClockAction(RowAction action)
    {
        if (WorldClockAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunWorldClockAction(kind);
        return true;
    }

    private void RunWorldClockAction(WorldClockActionKind kind)
    {
        _worldClock ??= new WorldClockController(
            Appearance,
            text => ((IActionPerformers)this).CopyText(text, _ => { }),
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case WorldClockActionKind.ToggleStrip:
                _worldClock.ToggleStrip();
                break;
            case WorldClockActionKind.CopyTimes:
                _worldClock.CopyTimes();
                break;
        }
    }

    private void ApplyWorldClockAppearance(string? appearance) =>
        _worldClock?.ApplyAppearance(appearance);

    private void DisposeWorldClock()
    {
        _worldClock?.Dispose();
        _worldClock = null;
    }
}
