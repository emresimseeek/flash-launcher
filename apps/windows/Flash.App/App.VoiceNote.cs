using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Local Voice Note and Offline On-Device Dictation HUD host wiring and shutdown cleanup.</summary>
public partial class App
{
    private VoiceNoteController? _voiceNote;

    private void AppendVoiceNoteActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(VoiceNoteAction.CreateRowActions());
    }

    private bool TryRunVoiceNoteShortcut(Shortcut shortcut)
    {
        if (VoiceNoteAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunVoiceNoteAction(VoiceNoteActionKind.ToggleHud);
        return true;
    }

    private bool TryRunVoiceNoteAction(RowAction action)
    {
        if (VoiceNoteAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunVoiceNoteAction(kind);
        return true;
    }

    private void RunVoiceNoteAction(VoiceNoteActionKind kind)
    {
        _voiceNote ??= new VoiceNoteController(
            CreateVoiceNoteStore(),
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case VoiceNoteActionKind.ToggleHud:
                _voiceNote.ToggleHud();
                break;
            case VoiceNoteActionKind.ToggleDictation:
                _voiceNote.ToggleDictation();
                break;
        }
    }

    private IVoiceNoteStore CreateVoiceNoteStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryVoiceNoteStore()
            : new FileVoiceNoteStore(Path.Combine(_paths.Data, "voice-notes.json"));

    private void ApplyVoiceNoteAppearance(string? appearance) =>
        _voiceNote?.ApplyAppearance(appearance);

    private void DisposeVoiceNote()
    {
        _voiceNote?.Dispose();
        _voiceNote = null;
    }
}
