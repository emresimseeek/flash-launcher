using Flash.App.Audio;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Audio;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Offline Synthesized DSP Ambient Focus Noise Mixer wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private AmbientNoiseController? _ambientNoise;

    private void AppendAmbientNoiseActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(AmbientNoiseAction.CreateRowActions());
    }

    private bool TryRunAmbientNoiseShortcut(Shortcut shortcut)
    {
        var open = AmbientNoiseAction.CreateRowActions()[0];
        if (open.Shortcut != shortcut)
        {
            return false;
        }
        RunAmbientNoiseAction(AmbientNoiseActionKind.OpenMixer);
        return true;
    }

    private bool TryRunAmbientNoiseAction(RowAction action)
    {
        if (AmbientNoiseAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunAmbientNoiseAction(kind);
        return true;
    }

    private void RunAmbientNoiseAction(AmbientNoiseActionKind kind)
    {
        _ambientNoise ??= new AmbientNoiseController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case AmbientNoiseActionKind.OpenMixer:
                _ambientNoise.ToggleMixerHud();
                break;
            case AmbientNoiseActionKind.TogglePlayback:
                _ambientNoise.TogglePlayback();
                break;
        }
    }

    private void ApplyAmbientNoiseAppearance(string? appearance) =>
        _ambientNoise?.ApplyAppearance(appearance);

    private void DisposeAmbientNoise()
    {
        _ambientNoise?.Dispose();
        _ambientNoise = null;
    }
}
