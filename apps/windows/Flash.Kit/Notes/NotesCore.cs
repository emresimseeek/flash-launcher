using Flash.Core;

namespace Flash.Kit.Notes;

/// <summary>A note as the window saves it; an empty <see cref="Id"/> creates one.</summary>
/// <param name="Id">The live note's id, or empty for a new note.</param>
/// <param name="Title">The title.</param>
/// <param name="Body">The Markdown body.</param>
/// <param name="IsPinned">Whether the note sorts first.</param>
public sealed record NoteDraft(string Id, string Title, string Body, bool IsPinned);

/// <summary>A task as the window saves it; an empty <see cref="Id"/> creates one.</summary>
/// <param name="Id">The live task's id, or empty for a new task.</param>
/// <param name="Title">The title.</param>
/// <param name="Notes">Plain-text notes.</param>
/// <param name="Priority">The priority.</param>
/// <param name="DueDate">A civil <c>YYYY-MM-DD</c> date, or empty.</param>
/// <param name="IsCompleted">Whether the task is done.</param>
public sealed record TaskDraft(string Id, string Title, string Notes, FlashTaskPriorityLevel Priority, string DueDate, bool IsCompleted);

/// <summary>The core's first-party notes and tasks calls the Notes &amp; Tasks window makes; production adapts
/// <see cref="Core"/>, the tests use a real core on a scratch folder or a fake that fails.</summary>
public interface INotesCore
{
    /// <summary>Live notes, pinned first, then newest updated.</summary>
    IReadOnlyList<FlashNoteItem> NotesList();

    /// <summary>Creates or updates a note and returns its id.</summary>
    string NotesSave(NoteDraft draft);

    /// <summary>Soft-deletes a note.</summary>
    void NotesDelete(string id);

    /// <summary>One note as YAML frontmatter plus its Markdown body.</summary>
    string NotesExportMarkdown(string id);

    /// <summary>Every live task, completed ones included.</summary>
    IReadOnlyList<FlashTaskItem> TasksList();

    /// <summary>Creates or updates a task and returns its id.</summary>
    string TasksSave(TaskDraft draft);

    /// <summary>Flips a task's completion and returns the new state.</summary>
    bool TasksToggle(string id);

    /// <summary>Soft-deletes a task.</summary>
    void TasksDelete(string id);
}

/// <summary>The production adapter over the core's notes and tasks calls.</summary>
public sealed class CoreNotes(Core.Core core) : INotesCore
{
    /// <inheritdoc />
    public IReadOnlyList<FlashNoteItem> NotesList() => core.NotesList();

    /// <inheritdoc />
    public string NotesSave(NoteDraft draft) => core.NotesSave(draft.Title, draft.Body, draft.Id, draft.IsPinned);

    /// <inheritdoc />
    public void NotesDelete(string id) => core.NotesDelete(id);

    /// <inheritdoc />
    public string NotesExportMarkdown(string id) => core.NotesExportMarkdown(id);

    /// <inheritdoc />
    public IReadOnlyList<FlashTaskItem> TasksList() => core.TasksList(includeCompleted: true);

    /// <inheritdoc />
    public string TasksSave(TaskDraft draft) =>
        core.TasksSave(draft.Title, draft.Notes, draft.Priority, draft.DueDate, draft.IsCompleted, draft.Id);

    /// <inheritdoc />
    public bool TasksToggle(string id) => core.TasksToggle(id);

    /// <inheritdoc />
    public void TasksDelete(string id) => core.TasksDelete(id);
}
