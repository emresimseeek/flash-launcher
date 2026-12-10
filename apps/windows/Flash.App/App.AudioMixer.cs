using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Per-App and Per-Device Audio Mixer HUD host wiring and shutdown cleanup.</summary>
public partial class App
{
    private AudioMixerController? _audioMixer;

    private void AppendAudioMixerActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(AudioMixerAction.CreateRowActions());
    }

    private bool TryRunAudioMixerShortcut(Shortcut shortcut)
    {
        if (AudioMixerAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunAudioMixerAction(AudioMixerActionKind.ToggleHud);
        return true;
    }

    private bool TryRunAudioMixerAction(RowAction action)
    {
        if (AudioMixerAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunAudioMixerAction(kind);
        return true;
    }

    private void RunAudioMixerAction(AudioMixerActionKind kind)
    {
        _audioMixer ??= new AudioMixerController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case AudioMixerActionKind.ToggleHud:
                _audioMixer.ToggleHud();
                break;
            case AudioMixerActionKind.OpenDevicesTab:
                _audioMixer.OpenDevicesTab();
                break;
            case AudioMixerActionKind.RefreshMixer:
                _audioMixer.RefreshNow();
                break;
        }
    }

    private void ApplyAudioMixerAppearance(string? appearance) =>
        _audioMixer?.ApplyAppearance(appearance);

    private void DisposeAudioMixer()
    {
        _audioMixer?.Dispose();
        _audioMixer = null;
    }
}
