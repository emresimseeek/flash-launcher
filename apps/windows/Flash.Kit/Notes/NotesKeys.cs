namespace Flash.Kit.Notes;

/// <summary>The keys the Notes &amp; Tasks window reads; every other key is <see cref="Other"/>.</summary>
public enum NotesKey
{
    /// <summary>A key the window leaves alone.</summary>
    Other,
    /// <summary>The 1 key.</summary>
    One,
    /// <summary>The 2 key.</summary>
    Two,
    /// <summary>N.</summary>
    N,
    /// <summary>F.</summary>
    F,
    /// <summary>P.</summary>
    P,
    /// <summary>T.</summary>
    T,
    /// <summary>E.</summary>
    E,
    /// <summary>The backslash key.</summary>
    Backslash,
    /// <summary>The [ key.</summary>
    OpenBracket,
    /// <summary>The ] key.</summary>
    CloseBracket,
    /// <summary>Up arrow.</summary>
    Up,
    /// <summary>Down arrow.</summary>
    Down,
    /// <summary>Enter.</summary>
    Enter,
    /// <summary>Delete.</summary>
    Delete,
}

/// <summary>A key with the modifiers held.</summary>
/// <param name="Key">The key.</param>
/// <param name="IsControlDown">Ctrl held.</param>
/// <param name="IsShiftDown">Shift held.</param>
/// <param name="IsAltDown">Alt held.</param>
public readonly record struct NotesChord(NotesKey Key, bool IsControlDown, bool IsShiftDown, bool IsAltDown);

/// <summary>What a chord does in the window.</summary>
public enum NotesCommand
{
    /// <summary>Not the window's: the focused control keeps the key.</summary>
    None,
    /// <summary>Ctrl+1.</summary>
    ShowNotes,
    /// <summary>Ctrl+2.</summary>
    ShowTasks,
    /// <summary>Ctrl+N: a new note, or the quick-add field.</summary>
    New,
    /// <summary>Ctrl+F: the search field, or the quick-add field.</summary>
    Search,
    /// <summary>Ctrl+P.</summary>
    TogglePreview,
    /// <summary>Ctrl+\.</summary>
    ToggleSidebar,
    /// <summary>Ctrl+[ or Alt+Up.</summary>
    Previous,
    /// <summary>Ctrl+] or Alt+Down.</summary>
    Next,
    /// <summary>Ctrl+Shift+P.</summary>
    PinNote,
    /// <summary>Ctrl+Shift+T.</summary>
    PinWindow,
    /// <summary>Ctrl+Shift+E.</summary>
    Export,
    /// <summary>Ctrl+Enter.</summary>
    ToggleTask,
    /// <summary>Ctrl+Shift+].</summary>
    NextFilter,
    /// <summary>Ctrl+Shift+[.</summary>
    PreviousFilter,
    /// <summary>Ctrl+Delete.</summary>
    Delete,
}

/// <summary>Which field holds the keyboard.</summary>
public enum NotesFocus
{
    /// <summary>No field of the window's own.</summary>
    None,
    /// <summary>The sidebar's search field.</summary>
    Search,
    /// <summary>The note title.</summary>
    Title,
    /// <summary>The Markdown editor.</summary>
    Editor,
    /// <summary>The task quick-add field.</summary>
    QuickAdd,
}

/// <summary>
/// The window's keyboard, the Mac's with Ctrl for Command and Alt for Option. Command+Backspace becomes
/// Ctrl+Delete, and it yields to a text field that still has text, where Windows deletes the next word.
/// </summary>
public static class NotesKeys
{
    /// <summary>The footer's hint while the notes tab shows.</summary>
    public const string NotesHint =
        "Ctrl+N New  ·  Ctrl+[ ] Switch  ·  Ctrl+P Preview  ·  Ctrl+\\ Zen  ·  Ctrl+F Search  ·  Ctrl+2 Tasks";

    /// <summary>The footer's hint while the tasks tab shows.</summary>
    public const string TasksHint =
        "Alt+↑↓ Select  ·  Ctrl+Enter Complete  ·  Ctrl+Del Delete  ·  Ctrl+Shift+[ ] Filter  ·  Ctrl+1 Notes";

    /// <summary>The command for <paramref name="chord"/>; <paramref name="isInFieldWithText"/> says the focused
    /// text field still holds text.</summary>
    public static NotesCommand Decide(NotesChord chord, bool isInFieldWithText)
    {
        if (chord.IsAltDown && !chord.IsControlDown && !chord.IsShiftDown)
        {
            return chord.Key switch
            {
                NotesKey.Up => NotesCommand.Previous,
                NotesKey.Down => NotesCommand.Next,
                _ => NotesCommand.None,
            };
        }
        if (!chord.IsControlDown || chord.IsAltDown)
        {
            return NotesCommand.None;
        }
        return chord.IsShiftDown ? Shifted(chord.Key) : Plain(chord.Key, isInFieldWithText);
    }

    private static NotesCommand Shifted(NotesKey key) => key switch
    {
        NotesKey.P => NotesCommand.PinNote,
        NotesKey.T => NotesCommand.PinWindow,
        NotesKey.E => NotesCommand.Export,
        NotesKey.CloseBracket => NotesCommand.NextFilter,
        NotesKey.OpenBracket => NotesCommand.PreviousFilter,
        _ => NotesCommand.None,
    };

    private static NotesCommand Plain(NotesKey key, bool isInFieldWithText) => key switch
    {
        NotesKey.One => NotesCommand.ShowNotes,
        NotesKey.Two => NotesCommand.ShowTasks,
        NotesKey.N => NotesCommand.New,
        NotesKey.F => NotesCommand.Search,
        NotesKey.P => NotesCommand.TogglePreview,
        NotesKey.Backslash => NotesCommand.ToggleSidebar,
        NotesKey.OpenBracket => NotesCommand.Previous,
        NotesKey.CloseBracket => NotesCommand.Next,
        NotesKey.Enter => NotesCommand.ToggleTask,
        NotesKey.Delete when !isInFieldWithText => NotesCommand.Delete,
        _ => NotesCommand.None,
    };

    /// <summary>Runs <paramref name="command"/> on <paramref name="model"/> and returns where the keyboard goes
    /// next, or null to leave it.</summary>
    public static NotesFocus? Run(NotesCommand command, NotesWindowModel model)
    {
        var notes = model.ActiveTab == NotesTab.Notes;
        switch (command)
        {
            case NotesCommand.ShowNotes:
                model.ShowTab(NotesTab.Notes);
                return TabFocus(model);
            case NotesCommand.ShowTasks:
                model.ShowTab(NotesTab.Tasks);
                return NotesFocus.QuickAdd;
            case NotesCommand.New:
                return New(model);
            case NotesCommand.Search:
                if (!notes)
                {
                    return NotesFocus.QuickAdd;
                }
                model.SetSidebarVisible(true);
                return NotesFocus.Search;
            case NotesCommand.TogglePreview when notes && model.SelectedNoteId is not null:
                model.ToggleEditorMode();
                return model.EditorMode == NoteEditorMode.Edit ? NotesFocus.Editor : null;
            case NotesCommand.ToggleSidebar when notes:
                model.SetSidebarVisible(!model.IsSidebarVisible);
                return null;
            case NotesCommand.Previous or NotesCommand.Next:
                var delta = command == NotesCommand.Next ? 1 : -1;
                _ = notes ? model.SelectAdjacentNote(delta) : model.SelectAdjacentTask(delta);
                return null;
            default:
                return RunRest(command, model, notes);
        }
    }

    private static NotesFocus? RunRest(NotesCommand command, NotesWindowModel model, bool notes)
    {
        switch (command)
        {
            case NotesCommand.PinNote when notes:
                model.TogglePinSelectedNote();
                break;
            case NotesCommand.PinWindow:
                model.ToggleAlwaysOnTop();
                break;
            case NotesCommand.Export when notes:
                _ = model.ExportSelectedNoteAsync();
                break;
            case NotesCommand.ToggleTask when !notes:
                _ = model.ToggleFocusedTask();
                break;
            case NotesCommand.NextFilter when !notes:
                model.CycleFilter(1);
                break;
            case NotesCommand.PreviousFilter when !notes:
                model.CycleFilter(-1);
                break;
            case NotesCommand.Delete when notes:
                model.DeleteSelectedNote();
                break;
            case NotesCommand.Delete:
                _ = model.DeleteFocusedTask();
                break;
            default:
                break;
        }
        return null;
    }

    /// <summary>A new note focused on its title, or the quick-add field on the tasks tab.</summary>
    public static NotesFocus New(NotesWindowModel model)
    {
        if (model.ActiveTab != NotesTab.Notes)
        {
            return NotesFocus.QuickAdd;
        }
        model.CreateNewNote();
        return NotesFocus.Title;
    }

    /// <summary>Where the keyboard goes when a tab shows.</summary>
    public static NotesFocus TabFocus(NotesWindowModel model) =>
        model.ActiveTab == NotesTab.Tasks ? NotesFocus.QuickAdd
        : model.SelectedNoteId is null ? NotesFocus.Search : NotesFocus.Editor;

    /// <summary>Where the keyboard goes when the window opens: an untouched new note's title, else as for the tab.</summary>
    public static NotesFocus InitialFocus(NotesWindowModel model) =>
        model.ActiveTab == NotesTab.Notes && model.SelectedNoteId is not null
            && model.DraftTitle == NotesText.UntitledNote && model.DraftBody.Length == 0
            ? NotesFocus.Title
            : TabFocus(model);

    /// <summary>Esc steps back one level: clears the search, leaves it for the editor, leaves the preview, or
    /// clears the quick-add line. Returns where the keyboard goes, or null to leave it.</summary>
    public static NotesFocus? Escape(NotesWindowModel model, NotesFocus focus)
    {
        if (model.ActiveTab == NotesTab.Tasks)
        {
            if (model.QuickAddText.Length > 0)
            {
                model.ClearQuickAdd();
                return NotesFocus.QuickAdd;
            }
            return null;
        }
        if (focus == NotesFocus.Search && model.SearchQuery.Length > 0)
        {
            model.SetSearchQuery("");
            return NotesFocus.Search;
        }
        if (focus == NotesFocus.Search && model.SelectedNoteId is not null)
        {
            return NotesFocus.Editor;
        }
        if (model.EditorMode == NoteEditorMode.Preview)
        {
            model.SetEditorMode(NoteEditorMode.Edit);
            return NotesFocus.Editor;
        }
        return null;
    }
}
