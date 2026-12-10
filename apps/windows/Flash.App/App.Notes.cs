using Flash.App.Notes;
using Flash.Kit.Actions;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>The floating Notes &amp; Tasks window: opened by the core's notes rows, refreshed by its change events.</summary>
public partial class App
{
    private NotesWindowController? _notes;

    void IActionPerformers.OpenNotesWindow(string target)
    {
        if (_quitting || _core is null || _timers is null)
        {
            return;
        }
        _notes ??= new NotesWindowController(_core, _timers, Appearance, _uiState ?? new MemoryStore());
        _notes.Show(target);
    }

    private void OnNotesChanged() => _notes?.HandleNotesChanged();

    private void ApplyNotesAppearance(string? appearance) => _notes?.ApplyAppearance(appearance);

    private void DisposeNotes()
    {
        _notes?.Dispose();
        _notes = null;
    }
}
