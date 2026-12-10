using Flash.App.Audio;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Audio;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Global Mic Mute Toggle and LED indicator action wiring and shutdown cleanup.</summary>
public partial class App
{
    private MicMuteController? _micMute;

    private void AppendMicMuteAction(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null)
        {
            return;
        }
        if (_session.Scope is not (SearchScope.AudioInput or SearchScope.AudioOutput)
            && !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.Add(MicMuteAction.CreateRowAction());
    }

    private bool TryRunMicMuteShortcut(Shortcut shortcut)
    {
        if (shortcut != MicMuteAction.CreateRowAction().Shortcut)
        {
            return false;
        }
        ToggleMicMute();
        return true;
    }

    private bool TryRunMicMuteAction(RowAction action)
    {
        if (!MicMuteAction.IsMatch(action))
        {
            return false;
        }
        HideActionsPanel();
        ToggleMicMute();
        return true;
    }

    private void ToggleMicMute()
    {
        _micMute ??= new MicMuteController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        _micMute.Toggle();
    }

    private void ApplyMicMuteAppearance(string? appearance) =>
        _micMute?.ApplyAppearance(appearance);

    private void CloseMicMute()
    {
        _micMute?.Close();
        _micMute = null;
    }
}
