using Flash.Core;
using Flash.Kit.Apps;

namespace Flash.Kit.Notes;

/// <summary>The window's two tabs.</summary>
public enum NotesTab
{
    /// <summary>Markdown notes.</summary>
    Notes,
    /// <summary>Flash tasks.</summary>
    Tasks,
}

/// <summary>The task list's filter tabs, in the order the filter keys cycle them.</summary>
public enum TaskFilter
{
    /// <summary>Open tasks due today or overdue.</summary>
    Today,
    /// <summary>Open tasks due after today.</summary>
    Upcoming,
    /// <summary>Every open task.</summary>
    All,
    /// <summary>Done tasks.</summary>
    Completed,
}

/// <summary>Whether the note body shows as editable Markdown or as the rendered preview.</summary>
public enum NoteEditorMode
{
    /// <summary>The Markdown editor.</summary>
    Edit,
    /// <summary>The rendered preview.</summary>
    Preview,
}

/// <summary>What the always-on-top Notes &amp; Tasks window needs from the app.</summary>
/// <param name="Core">The notes and tasks calls.</param>
/// <param name="Timers">The UI thread's one-shot timers (the autosave debounce).</param>
/// <param name="Now">The local clock.</param>
/// <param name="Export">Saves a Markdown file under a suggested name; true when it was written.</param>
/// <param name="Settings">Reads and writes the <c>[notes]</c> settings through the core; null keeps the defaults.</param>
public sealed record NotesWindowDeps(
    INotesCore Core,
    IUiTimers Timers,
    Func<DateTime> Now,
    Func<string, string, Task<bool>> Export,
    INotesSettings? Settings = null);

/// <summary>
/// State and commands of the floating Markdown Notes &amp; Tasks window, as on the Mac: a debounced autosave
/// that never drops a draft, the quick-add tokens, the task filters and the keyboard stepping. All data comes
/// from the core; nothing is kept here across a reload except an unsaved draft.
/// </summary>
public sealed partial class NotesWindowModel(NotesWindowDeps deps)
{
    /// <summary>How long typing may pause before the draft is saved.</summary>
    public static readonly TimeSpan AutosaveDelay = TimeSpan.FromMilliseconds(300);

    /// <summary>The filter pills in the order they show and the filter keys cycle them.</summary>
    public static IReadOnlyList<TaskFilter> FilterOrder { get; } = new[] { TaskFilter.Today, TaskFilter.Upcoming, TaskFilter.All, TaskFilter.Completed };

    private IDisposable? _autosave;
    private ulong _autosaveGeneration;

    /// <summary>Raised after any state change the window draws.</summary>
    public event Action? Changed;

    /// <summary>Raised when the user flips Always on Top, so the window's presenter follows.</summary>
    public event Action<bool>? AlwaysOnTopChanged;

    /// <summary>The visible tab.</summary>
    public NotesTab ActiveTab { get; private set; } = NotesTab.Notes;

    /// <summary>Whether the window floats above other windows.</summary>
    public bool IsAlwaysOnTop { get; private set; } = true;

    /// <summary>Whether the notes list shows beside the editor.</summary>
    public bool IsSidebarVisible { get; private set; } = true;

    /// <summary>The last failure line, or null.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Live notes, pinned first.</summary>
    public IReadOnlyList<FlashNoteItem> Notes { get; private set; } = [];

    /// <summary>The sidebar's search text.</summary>
    public string SearchQuery { get; private set; } = "";

    /// <summary>The note in the editor, or null.</summary>
    public string? SelectedNoteId { get; private set; }

    /// <summary>The editor's title.</summary>
    public string DraftTitle { get; private set; } = "";

    /// <summary>The editor's Markdown body.</summary>
    public string DraftBody { get; private set; } = "";

    /// <summary>Whether the selected note is pinned.</summary>
    public bool IsDraftPinned { get; private set; }

    /// <summary>Edit or preview.</summary>
    public NoteEditorMode EditorMode { get; private set; } = NoteEditorMode.Edit;

    /// <summary>Whether the draft holds edits not yet saved.</summary>
    public bool IsDirty { get; private set; }

    /// <summary>Every live task, completed ones included.</summary>
    public IReadOnlyList<FlashTaskItem> Tasks { get; private set; } = [];

    /// <summary>The task list's filter.</summary>
    public TaskFilter Filter { get; private set; } = TaskFilter.All;

    /// <summary>The task the keyboard acts on, or null.</summary>
    public string? FocusedTaskId { get; private set; }

    /// <summary>The quick-add field's text.</summary>
    public string QuickAddText { get; private set; } = "";

    /// <summary>The quick-add priority picker.</summary>
    public FlashTaskPriorityLevel QuickAddPriority { get; private set; } = FlashTaskPriorityLevel.None;

    /// <summary>The quick-add due picker, or empty.</summary>
    public string QuickAddDueDate { get; private set; } = "";

    /// <summary>Today as a civil date.</summary>
    public string Today => NotesText.IsoDate(deps.Now());

    /// <summary>Tomorrow as a civil date.</summary>
    public string Tomorrow => NotesText.IsoDate(deps.Now().AddDays(1));

    /// <summary>Notes whose title or body holds the search text.</summary>
    public IReadOnlyList<FlashNoteItem> FilteredNotes
    {
        get
        {
            var needle = SearchQuery.Trim();
            return needle.Length == 0
                ? Notes
                : Notes.Where(n => n.Title.Contains(needle, StringComparison.CurrentCultureIgnoreCase)
                    || n.Body.Contains(needle, StringComparison.CurrentCultureIgnoreCase)).ToList();
        }
    }

    /// <summary>Tasks under the current filter.</summary>
    public IReadOnlyList<FlashTaskItem> FilteredTasks => TasksIn(Filter);

    /// <summary>How many tasks <paramref name="filter"/> holds, for its tab.</summary>
    public int TaskCount(TaskFilter filter) => filter == TaskFilter.All ? Tasks.Count(t => !t.IsCompleted) : TasksIn(filter).Count;

    /// <summary>Everything the task rows draw from. A redraw with the same key keeps its rows, so typing in a field
    /// never rebuilds the list under it.</summary>
    public string TaskRowsKey =>
        string.Join('\n', FilteredTasks.Select(t => $"{t.Id}\t{t.Title}\t{t.Notes}\t{t.Priority}\t{t.DueDate}\t{t.IsCompleted}"))
            + $"\u0001{FocusedTaskId}\u0001{Today}";

    /// <summary>Everything the filter pills draw from: the filter and each filter's count.</summary>
    public string FiltersKey => Filter + string.Concat(FilterOrder.Select(f => $"\t{TaskCount(f)}")) + (MoveCheckedTasksDown ? "\tdown" : "");

    /// <summary>The preview's blocks for the draft.</summary>
    public IReadOnlyList<MarkdownBlock> PreviewBlocks => NotesText.Blocks(DraftBody);

    /// <summary>The draft's word count.</summary>
    public int DraftWordCount => NotesText.WordCount(DraftBody);

    /// <summary>The draft's character count.</summary>
    public int DraftCharCount => NotesText.CharCount(DraftBody);

    private List<FlashTaskItem> TasksIn(TaskFilter filter)
    {
        var today = Today;
        return filter switch
        {
            TaskFilter.Today => Tasks.Where(t => !t.IsCompleted && t.DueDate.Length > 0 && string.CompareOrdinal(t.DueDate, today) <= 0).ToList(),
            TaskFilter.Upcoming => Tasks.Where(t => !t.IsCompleted && t.DueDate.Length > 0 && string.CompareOrdinal(t.DueDate, today) > 0).ToList(),
            TaskFilter.Completed => Tasks.Where(t => t.IsCompleted).ToList(),
            _ => OrderedForAll(Tasks, MoveCheckedTasksDown),
        };
    }

    /// <summary>Re-reads notes and tasks; an unsaved draft survives.</summary>
    public void Reload()
    {
        try
        {
            Notes = deps.Core.NotesList();
            Tasks = deps.Core.TasksList();
            ReconcileSelectionAfterReload();
        }
        catch (FlashException)
        {
            StatusMessage = "Could not load notes or tasks.";
        }
        Changed?.Invoke();
    }

    /// <summary>Routes an open target: empty, <c>new</c>, <c>tab:tasks</c>, <c>task:&lt;id&gt;</c> or a note id.</summary>
    public void ApplyOpenTarget(string target)
    {
        StatusMessage = null;
        if (target == "new")
        {
            ActiveTab = NotesTab.Notes;
            CreateNewNote();
            return;
        }
        if (target == "tab:tasks")
        {
            ActiveTab = NotesTab.Tasks;
        }
        else if (target.StartsWith("task:", StringComparison.Ordinal))
        {
            var id = target["task:".Length..];
            ActiveTab = NotesTab.Tasks;
            FocusedTaskId = id;
            Filter = Tasks.FirstOrDefault(t => t.Id == id) is { IsCompleted: true } ? TaskFilter.Completed : TaskFilter.All;
        }
        else if (target.Length > 0 && Notes.Any(n => n.Id == target))
        {
            ActiveTab = NotesTab.Notes;
            SelectNote(target);
        }
        else if (SelectedNoteId is null && Notes.Count > 0)
        {
            LoadDraft(Notes[0]);
        }
        Changed?.Invoke();
    }

    /// <summary>Shows <paramref name="tab"/>.</summary>
    public void ShowTab(NotesTab tab)
    {
        ActiveTab = tab;
        Changed?.Invoke();
    }

    /// <summary>Flips Always on Top.</summary>
    public void ToggleAlwaysOnTop() => SetAlwaysOnTop(!IsAlwaysOnTop);

    /// <summary>Sets Always on Top.</summary>
    public void SetAlwaysOnTop(bool enabled)
    {
        if (IsAlwaysOnTop == enabled)
        {
            return;
        }
        IsAlwaysOnTop = enabled;
        AlwaysOnTopChanged?.Invoke(enabled);
        Changed?.Invoke();
    }

    /// <summary>Shows or hides the notes list.</summary>
    public void SetSidebarVisible(bool visible)
    {
        IsSidebarVisible = visible;
        Changed?.Invoke();
    }

    /// <summary>Flips between the editor and the preview.</summary>
    public void ToggleEditorMode() => SetEditorMode(EditorMode == NoteEditorMode.Edit ? NoteEditorMode.Preview : NoteEditorMode.Edit);

    /// <summary>Sets the editor mode.</summary>
    public void SetEditorMode(NoteEditorMode mode)
    {
        EditorMode = mode;
        Changed?.Invoke();
    }

    /// <summary>Clears the failure line.</summary>
    public void DismissStatus()
    {
        StatusMessage = null;
        Changed?.Invoke();
    }

    /// <summary>Sets the sidebar's search text.</summary>
    public void SetSearchQuery(string text)
    {
        SearchQuery = text;
        Changed?.Invoke();
    }

    /// <summary>Sets the task filter.</summary>
    public void SetFilter(TaskFilter filter)
    {
        Filter = filter;
        Changed?.Invoke();
    }

    /// <summary>Sets the task the keyboard acts on.</summary>
    public void FocusTask(string? id)
    {
        FocusedTaskId = id;
        Changed?.Invoke();
    }

    /// <summary>Sets the quick-add text; no redraw, the field already shows it.</summary>
    public void SetQuickAddText(string text) => QuickAddText = text;

    /// <summary>Empties the quick-add line and redraws, so the field shows it at once.</summary>
    public void ClearQuickAdd()
    {
        QuickAddText = "";
        Changed?.Invoke();
    }

    /// <summary>Sets the quick-add priority picker.</summary>
    public void SetQuickAddPriority(FlashTaskPriorityLevel priority)
    {
        QuickAddPriority = priority;
        Changed?.Invoke();
    }

    /// <summary>Sets the quick-add due picker.</summary>
    public void SetQuickAddDueDate(string dueDate)
    {
        QuickAddDueDate = dueDate;
        Changed?.Invoke();
    }

    /// <summary>Steps the selected note through the filtered list, wrapping; false when there is none.</summary>
    public bool SelectAdjacentNote(int delta)
    {
        var list = FilteredNotes;
        if (list.Count == 0)
        {
            return false;
        }
        var index = IndexOf(list, n => n.Id == SelectedNoteId);
        SelectNote(index < 0 ? list[0].Id : list[Wrap(index + delta, list.Count)].Id);
        return true;
    }

    /// <summary>Deletes the selected note, if any.</summary>
    public void DeleteSelectedNote()
    {
        if (SelectedNoteId is { } id)
        {
            DeleteNote(id);
        }
    }

    /// <summary>Steps the focused task through the filtered list, wrapping; false when there is none.</summary>
    public bool SelectAdjacentTask(int delta)
    {
        var list = FilteredTasks;
        if (list.Count == 0)
        {
            FocusTask(null);
            return false;
        }
        var index = IndexOf(list, t => t.Id == FocusedTaskId);
        FocusTask(index < 0 ? list[0].Id : list[Wrap(index + delta, list.Count)].Id);
        return true;
    }

    /// <summary>Toggles the focused task, or the first one shown; false when the list is empty.</summary>
    public bool ToggleFocusedTask()
    {
        var list = FilteredTasks;
        if (list.Count == 0)
        {
            return false;
        }
        var shown = IndexOf(list, t => t.Id == FocusedTaskId);
        ToggleTask(list[Math.Max(shown, 0)].Id);
        return true;
    }

    /// <summary>Deletes the focused task, or the first one shown, and moves the focus to its neighbour.</summary>
    public bool DeleteFocusedTask()
    {
        var list = FilteredTasks;
        if (list.Count == 0)
        {
            return false;
        }
        var index = Math.Max(IndexOf(list, t => t.Id == FocusedTaskId), 0);
        var target = list[index].Id;
        if (list.Count > 1)
        {
            var next = list[Math.Min(index + 1, list.Count - 1)].Id;
            FocusedTaskId = next == target ? list[Math.Max(0, index - 1)].Id : next;
        }
        else
        {
            FocusedTaskId = null;
        }
        DeleteTask(target);
        return true;
    }

    /// <summary>Cycles the filter tabs, focusing the first task of the new one.</summary>
    public void CycleFilter(int delta)
    {
        var all = FilterOrder;
        Filter = all[Wrap(IndexOf(all, f => f == Filter) + delta, all.Count)];
        FocusedTaskId = FilteredTasks.FirstOrDefault()?.Id;
        Changed?.Invoke();
    }

    private static int Wrap(int index, int count) => ((index % count) + count) % count;

    private static int IndexOf<T>(IReadOnlyList<T> list, Func<T, bool> match)
    {
        for (var i = 0; i < list.Count; i++)
        {
            if (match(list[i]))
            {
                return i;
            }
        }
        return -1;
    }
}
