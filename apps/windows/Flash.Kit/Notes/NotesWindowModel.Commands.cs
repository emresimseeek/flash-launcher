using Flash.Core;

namespace Flash.Kit.Notes;

public sealed partial class NotesWindowModel
{
    /// <summary>Creates an untitled note, saves it at once and opens it in the editor.</summary>
    public void CreateNewNote()
    {
        FlushAutosave();
        StatusMessage = null;
        try
        {
            var id = deps.Core.NotesSave(new NoteDraft("", NotesText.UntitledNote, "", IsPinned: false));
            Notes = deps.Core.NotesList();
            EditorMode = NoteEditorMode.Edit;
            if (Notes.FirstOrDefault(n => n.Id == id) is { } created)
            {
                LoadDraft(created);
            }
            else
            {
                SelectedNoteId = id;
                DraftTitle = NotesText.UntitledNote;
                DraftBody = "";
                IsDraftPinned = false;
                IsDirty = false;
            }
        }
        catch (FlashException)
        {
            StatusMessage = "Could not create note.";
        }
        Changed?.Invoke();
    }

    /// <summary>Opens a note, saving the current draft first.</summary>
    public void SelectNote(string id)
    {
        if (id == SelectedNoteId)
        {
            return;
        }
        FlushAutosave();
        StatusMessage = null;
        if (Notes.FirstOrDefault(n => n.Id == id) is { } found)
        {
            LoadDraft(found);
        }
        Changed?.Invoke();
    }

    /// <summary>Takes the editor's title; it is saved after the typing pauses.</summary>
    public void UpdateDraftTitle(string value)
    {
        value = NotesText.WithLineFeeds(value);
        if (value != NotesText.WithLineFeeds(DraftTitle))
        {
            DraftTitle = value;
            ScheduleAutosave();
        }
    }

    /// <summary>Takes the editor's body; it is saved after the typing pauses.</summary>
    public void UpdateDraftBody(string value)
    {
        // The text box turns every line feed into a carriage return; opening a note must not make it dirty.
        value = NotesText.WithLineFeeds(value);
        if (value != NotesText.WithLineFeeds(DraftBody))
        {
            DraftBody = value;
            ScheduleAutosave();
        }
    }

    /// <summary>Pins or unpins the selected note and saves it now.</summary>
    public void TogglePinSelectedNote()
    {
        if (SelectedNoteId is not { } id)
        {
            return;
        }
        IsDraftPinned = !IsDraftPinned;
        IsDirty = true;
        Persist(id);
        Changed?.Invoke();
    }

    /// <summary>Deletes a note; when it was open, the next note opens.</summary>
    public void DeleteNote(string id)
    {
        if (id == SelectedNoteId)
        {
            CancelAutosave();
            IsDirty = false;
        }
        StatusMessage = null;
        try
        {
            deps.Core.NotesDelete(id);
            Notes = deps.Core.NotesList();
            if (SelectedNoteId == id)
            {
                if (Notes.Count > 0)
                {
                    LoadDraft(Notes[0]);
                }
                else
                {
                    ClearDraft();
                }
            }
        }
        catch (FlashException)
        {
            StatusMessage = "Could not delete note.";
        }
        Changed?.Invoke();
    }

    /// <summary>Saves the selected note and hands its Markdown to the save dialog; true when a file was written.</summary>
    public async Task<bool> ExportSelectedNoteAsync()
    {
        FlushAutosave();
        if (SelectedNoteId is not { } id)
        {
            return false;
        }
        StatusMessage = null;
        string markdown;
        try
        {
            markdown = deps.Core.NotesExportMarkdown(id);
        }
        catch (FlashException)
        {
            StatusMessage = "Could not export note.";
            Changed?.Invoke();
            return false;
        }
        var saved = await deps.Export(NotesText.SuggestedFilename(DraftTitle), markdown).ConfigureAwait(true);
        if (saved)
        {
            StatusMessage = "Exported Markdown file.";
            Changed?.Invoke();
        }
        return saved;
    }

    /// <summary>Saves a pending draft now (before a switch, a close or a quit).</summary>
    public void FlushAutosave()
    {
        CancelAutosave();
        if (IsDirty && SelectedNoteId is { } id)
        {
            Persist(id);
        }
    }

    // A generation guards against a timer that fires after a newer edit rescheduled it.
    private void ScheduleAutosave()
    {
        if (SelectedNoteId is null)
        {
            return;
        }
        IsDirty = true;
        CancelAutosave();
        var expected = ++_autosaveGeneration;
        _autosave = deps.Timers.Once(AutosaveDelay, () =>
        {
            if (_autosaveGeneration == expected)
            {
                FlushAutosave();
                Changed?.Invoke();
            }
        });
        Changed?.Invoke();
    }

    private void CancelAutosave()
    {
        _autosave?.Dispose();
        _autosave = null;
    }

    private void Persist(string id)
    {
        try
        {
            _ = deps.Core.NotesSave(new NoteDraft(id, DraftTitle, DraftBody, IsDraftPinned));
            IsDirty = false;
            Notes = deps.Core.NotesList();
        }
        catch (FlashException)
        {
            StatusMessage = "Could not save note.";
        }
    }

    private void ReconcileSelectionAfterReload()
    {
        if (SelectedNoteId is not { } id || Notes.FirstOrDefault(n => n.Id == id) is not { } existing)
        {
            if (Notes.Count > 0)
            {
                LoadDraft(Notes[0]);
            }
            else if (SelectedNoteId is not null)
            {
                ClearDraft();
            }
            return;
        }
        if (!IsDirty)
        {
            DraftTitle = existing.Title;
            DraftBody = existing.Body;
            IsDraftPinned = existing.IsPinned;
        }
    }

    private void LoadDraft(FlashNoteItem note)
    {
        SelectedNoteId = note.Id;
        DraftTitle = note.Title;
        DraftBody = note.Body;
        IsDraftPinned = note.IsPinned;
        IsDirty = false;
    }

    private void ClearDraft()
    {
        SelectedNoteId = null;
        DraftTitle = "";
        DraftBody = "";
        IsDraftPinned = false;
        IsDirty = false;
    }

    /// <summary>Adds the quick-add line as a task, reading its inline tokens.</summary>
    public void AddTaskFromQuickAdd()
    {
        var trimmed = QuickAddText.Trim();
        if (trimmed.Length == 0)
        {
            return;
        }
        StatusMessage = null;
        var parsed = NotesText.ParseQuickAdd(new QuickAddInput(trimmed, Today, Tomorrow, QuickAddPriority, QuickAddDueDate));
        if (parsed.Title.Length == 0)
        {
            return;
        }
        try
        {
            var id = deps.Core.TasksSave(new TaskDraft("", parsed.Title, "", parsed.Priority, parsed.DueDate, IsCompleted: false));
            QuickAddText = "";
            QuickAddPriority = FlashTaskPriorityLevel.None;
            QuickAddDueDate = "";
            FocusedTaskId = id;
            Tasks = deps.Core.TasksList();
            if (Filter == TaskFilter.Completed)
            {
                Filter = TaskFilter.All;
            }
        }
        catch (FlashException)
        {
            StatusMessage = "Could not add task.";
        }
        Changed?.Invoke();
    }

    /// <summary>Flips a task's completion.</summary>
    public void ToggleTask(string id) => MutateTasks(() => _ = deps.Core.TasksToggle(id), "Could not update task.");

    /// <summary>Sets a task's priority.</summary>
    public void SetTaskPriority(string id, FlashTaskPriorityLevel priority)
    {
        if (Tasks.FirstOrDefault(t => t.Id == id) is { } task)
        {
            MutateTasks(() => _ = deps.Core.TasksSave(Draft(task) with { Priority = priority }), "Could not update task priority.");
        }
    }

    /// <summary>Sets or clears a task's due date.</summary>
    public void SetTaskDueDate(string id, string dueDate)
    {
        if (Tasks.FirstOrDefault(t => t.Id == id) is { } task)
        {
            MutateTasks(() => _ = deps.Core.TasksSave(Draft(task) with { DueDate = dueDate }), "Could not update due date.");
        }
    }

    /// <summary>Deletes a task.</summary>
    public void DeleteTask(string id)
    {
        MutateTasks(() => deps.Core.TasksDelete(id), "Could not delete task.");
        if (FocusedTaskId == id)
        {
            FocusTask(null);
        }
    }

    private static TaskDraft Draft(FlashTaskItem task) =>
        new(task.Id, task.Title, task.Notes, task.Priority, task.DueDate, task.IsCompleted);

    private void MutateTasks(Action change, string failure)
    {
        StatusMessage = null;
        try
        {
            change();
            Tasks = deps.Core.TasksList();
        }
        catch (FlashException)
        {
            StatusMessage = failure;
        }
        Changed?.Invoke();
    }
}
