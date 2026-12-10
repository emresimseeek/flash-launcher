using Flash.Core;
using Flash.Kit.Notes;
using FlashCore = Flash.Core.Core;

namespace Flash.Kit.Tests;

/// <summary>The floating Notes &amp; Tasks window's model on a real core in a scratch folder, as the Mac's tests run it.</summary>
public sealed class NotesWindowTests
{
    private static readonly DateTime _fixed = new(2026, 12, 6, 12, 0, 0, DateTimeKind.Local);

    private sealed class Rig : IDisposable
    {
        private readonly Scratch _dir;

        public Rig(string name, Func<string, string, Task<bool>>? export = null)
        {
            _dir = new Scratch($"notes-{name}");
            Core = new FlashCore(new CoreConfig { DataDir = _dir.Path, OnEvent = _ => { }, Features2 = CoreFeatures2.Notes });
            Notes = new CoreNotes(Core);
            Model = new NotesWindowModel(new NotesWindowDeps(Notes, Timers, () => _fixed, export ?? ((_, _) => Task.FromResult(true))));
        }

        public FlashCore Core { get; }

        public CoreNotes Notes { get; }

        public FakeTimers Timers { get; } = new();

        public NotesWindowModel Model { get; }

        public void Open(string target)
        {
            Model.Reload();
            Model.ApplyOpenTarget(target);
        }

        public void Dispose()
        {
            Model.FlushAutosave();
            Core.Dispose();
            _dir.Dispose();
        }
    }

    [Fact]
    public void NotesCrudPinSearchAndDebouncedAutosave()
    {
        using var rig = new Rig("autosave");
        var model = rig.Model;
        rig.Open("new");
        var first = Assert.IsType<string>(model.SelectedNoteId);
        Assert.Single(model.Notes);

        model.UpdateDraftTitle("Release Plan");
        model.UpdateDraftBody("# Goals\n- Ship notes\n- Ship tasks");
        Assert.True(model.IsDirty);
        var pending = Assert.Single(rig.Timers.Live);
        Assert.Equal(NotesWindowModel.AutosaveDelay, pending.Delay);
        Assert.Equal(NotesText.UntitledNote, rig.Notes.NotesList().Single(n => n.Id == first).Title);

        rig.Timers.FireAll();
        Assert.False(model.IsDirty);
        var saved = rig.Notes.NotesList().Single(n => n.Id == first);
        Assert.Equal("Release Plan", saved.Title);
        Assert.Equal("# Goals\n- Ship notes\n- Ship tasks", saved.Body);

        model.CreateNewNote();
        var second = Assert.IsType<string>(model.SelectedNoteId);
        model.UpdateDraftTitle("Shopping List");
        model.UpdateDraftBody("Coffee beans");
        model.FlushAutosave();

        model.SelectNote(first);
        model.TogglePinSelectedNote();
        Assert.Equal(first, model.Notes[0].Id);
        Assert.True(model.Notes[0].IsPinned);

        model.SetSearchQuery("coffee");
        Assert.Equal([second], model.FilteredNotes.Select(n => n.Id));
        model.SetSearchQuery("");

        model.DeleteNote(second);
        Assert.Equal([first], model.Notes.Select(n => n.Id));
    }

    [Fact]
    public void AStaleAutosaveTimerDoesNotSaveTwice()
    {
        using var rig = new Rig("stale");
        rig.Open("new");
        rig.Model.UpdateDraftBody("a");
        rig.Model.UpdateDraftBody("ab");
        // The first timer was cancelled by the second edit; only one is live.
        Assert.Single(rig.Timers.Live);
        rig.Timers.FireAll();
        Assert.Equal("ab", rig.Notes.NotesList().Single().Body);
    }

    [Fact]
    public async Task MarkdownExportHandsFrontmatterAndBodyToTheSaveDialog()
    {
        string? name = null;
        string? body = null;
        using var rig = new Rig("export", (n, md) =>
        {
            name = n;
            body = md;
            return Task.FromResult(true);
        });
        rig.Open("new");
        rig.Model.UpdateDraftTitle("Design/Notes");
        rig.Model.UpdateDraftBody("## Summary\n**Bold** and `code`");
        rig.Model.TogglePinSelectedNote();

        Assert.True(await rig.Model.ExportSelectedNoteAsync());
        Assert.Equal("Design-Notes.md", name);
        Assert.Contains("title: \"Design/Notes\"", body, StringComparison.Ordinal);
        Assert.Contains("pinned: true", body, StringComparison.Ordinal);
        Assert.Contains("## Summary\n**Bold** and `code`", body, StringComparison.Ordinal);
        Assert.Equal("Exported Markdown file.", rig.Model.StatusMessage);

        var blocks = rig.Model.PreviewBlocks;
        Assert.Equal(2, blocks.Count);
        Assert.Equal(new MarkdownBlock(MarkdownBlockKind.Heading2, "Summary"), blocks[0]);
    }

    [Fact]
    public void TasksQuickAddPriorityDueFiltersAndToggle()
    {
        using var rig = new Rig("tasks");
        var model = rig.Model;
        rig.Open("tab:tasks");
        Assert.Equal(NotesTab.Tasks, model.ActiveTab);

        model.SetQuickAddText("Ship release !high today");
        model.AddTaskFromQuickAdd();
        model.SetQuickAddText("Write blog post !med tomorrow");
        model.AddTaskFromQuickAdd();
        model.SetQuickAddText("Clean desk");
        model.SetQuickAddPriority(FlashTaskPriorityLevel.Low);
        model.AddTaskFromQuickAdd();

        Assert.Equal(1, model.TaskCount(TaskFilter.Today));
        Assert.Equal(1, model.TaskCount(TaskFilter.Upcoming));
        Assert.Equal(3, model.TaskCount(TaskFilter.All));
        Assert.Equal(0, model.TaskCount(TaskFilter.Completed));
        Assert.Equal(FlashTaskPriorityLevel.Low, model.Tasks.Single(t => t.Title == "Clean desk").Priority);

        model.SetFilter(TaskFilter.Today);
        var today = Assert.Single(model.FilteredTasks);
        Assert.Equal("Ship release", today.Title);
        Assert.Equal(FlashTaskPriorityLevel.High, today.Priority);

        model.SetFilter(TaskFilter.Upcoming);
        Assert.Equal("2026-12-07", Assert.Single(model.FilteredTasks).DueDate);

        model.ToggleTask(today.Id);
        Assert.Equal(0, model.TaskCount(TaskFilter.Today));
        Assert.Equal(2, model.TaskCount(TaskFilter.All));
        Assert.Equal(1, model.TaskCount(TaskFilter.Completed));

        model.SetTaskPriority(today.Id, FlashTaskPriorityLevel.Medium);
        model.SetTaskDueDate(today.Id, "");
        var edited = model.Tasks.Single(t => t.Id == today.Id);
        Assert.Equal(FlashTaskPriorityLevel.Medium, edited.Priority);
        Assert.Equal("", edited.DueDate);
        Assert.True(edited.IsCompleted);

        model.DeleteTask(today.Id);
        Assert.Equal(0, model.TaskCount(TaskFilter.Completed));
    }

    [Fact]
    public void TypingLeavesTheTaskRowsAndFiltersAsDrawn()
    {
        using var rig = new Rig("task-keys");
        var model = rig.Model;
        rig.Open("tab:tasks");
        model.SetQuickAddText("Ship release !high today");
        model.AddTaskFromQuickAdd();
        var (rows, filters) = (model.TaskRowsKey, model.FiltersKey);
        model.SetQuickAddText("Clean d");
        model.SetQuickAddText("Clean desk");
        Assert.Equal(rows, model.TaskRowsKey);
        Assert.Equal(filters, model.FiltersKey);
        var task = Assert.Single(model.Tasks);
        model.FocusTask(null);
        Assert.NotEqual(rows, model.TaskRowsKey);
        rows = model.TaskRowsKey;
        model.ToggleTask(task.Id);
        Assert.NotEqual(rows, model.TaskRowsKey);
        Assert.NotEqual(filters, model.FiltersKey);
    }

    [Fact]
    public void NotesChangedRefreshKeepsAnUnsavedDraft()
    {
        using var rig = new Rig("live-refresh");
        var id = rig.Notes.NotesSave(new NoteDraft("", "Initial", "v1", false));
        rig.Open(id);
        Assert.Equal("v1", rig.Model.DraftBody);

        _ = rig.Notes.NotesSave(new NoteDraft("", "Synced Note", "from remote", false));
        _ = rig.Notes.TasksSave(new TaskDraft("", "Synced Task", "", FlashTaskPriorityLevel.High, "", false));
        rig.Model.Reload();
        Assert.Equal(2, rig.Model.Notes.Count);
        Assert.Equal("Synced Task", Assert.Single(rig.Model.Tasks).Title);

        rig.Model.UpdateDraftBody("unsaved typing");
        rig.Model.Reload();
        Assert.Equal("unsaved typing", rig.Model.DraftBody);
    }

    [Fact]
    public void OpenTargetsRouteToTabsTasksAndNotes()
    {
        using var rig = new Rig("targets");
        var a = rig.Notes.NotesSave(new NoteDraft("", "A", "", false));
        var b = rig.Notes.NotesSave(new NoteDraft("", "B", "", false));
        var done = rig.Notes.TasksSave(new TaskDraft("", "Done", "", FlashTaskPriorityLevel.None, "", true));
        rig.Open(a);
        Assert.Equal(a, rig.Model.SelectedNoteId);

        rig.Model.ApplyOpenTarget($"task:{done}");
        Assert.Equal(NotesTab.Tasks, rig.Model.ActiveTab);
        Assert.Equal(TaskFilter.Completed, rig.Model.Filter);
        Assert.Equal(done, rig.Model.FocusedTaskId);

        rig.Model.ApplyOpenTarget(b);
        Assert.Equal(NotesTab.Notes, rig.Model.ActiveTab);
        Assert.Equal(b, rig.Model.SelectedNoteId);
    }

    [Theory]
    [InlineData("2024-02-29", true)]
    [InlineData("2000-02-29", true)]
    [InlineData("1970-01-01", true)]
    [InlineData("2025-02-29", false)]
    [InlineData("2100-02-29", false)]
    [InlineData("2026-02-31", false)]
    [InlineData("1969-12-31", false)]
    [InlineData("2026-+1-+1", false)]
    [InlineData("+026-01-01", false)]
    [InlineData("--2026-01-01", false)]
    [InlineData("٢٠٢٦-٠١-٠١", false)]
    public void CivilDatesAreStrict(string value, bool isDate) => Assert.Equal(isDate, NotesText.IsIsoDate(value));

    [Fact]
    public void QuickAddKeepsBadDatesAndTokenOnlyLinesLiterally()
    {
        using var rig = new Rig("quick-add");
        var model = rig.Model;
        rig.Open("tab:tasks");

        model.SetQuickAddText("Review budget 2026-02-31");
        model.AddTaskFromQuickAdd();
        Assert.Null(model.StatusMessage);
        Assert.Equal("", model.Tasks.Single(t => t.Title == "Review budget 2026-02-31").DueDate);

        model.SetQuickAddText("Audit leap 2024-02-29");
        model.AddTaskFromQuickAdd();
        Assert.Equal("2024-02-29", model.Tasks.Single(t => t.Title == "Audit leap").DueDate);

        model.SetQuickAddText("!high tomorrow");
        model.AddTaskFromQuickAdd();
        var literal = model.Tasks.Single(t => t.Title == "!high tomorrow");
        Assert.Equal(FlashTaskPriorityLevel.None, literal.Priority);
        Assert.Equal("", literal.DueDate);

        model.SetQuickAddText("!high tomorrow");
        model.SetQuickAddPriority(FlashTaskPriorityLevel.Low);
        model.SetQuickAddDueDate("2026-12-10");
        model.AddTaskFromQuickAdd();
        Assert.Contains(model.Tasks, t => t.Title == "!high tomorrow" && t.Priority == FlashTaskPriorityLevel.Low && t.DueDate == "2026-12-10");
    }

    [Fact]
    public void KeyboardHelpersStepNotesTasksAndFilters()
    {
        using var rig = new Rig("keys");
        var model = rig.Model;
        rig.Open("new");
        var first = model.SelectedNoteId!;
        model.UpdateDraftTitle("First Note");
        model.UpdateDraftBody("one two three four");
        Assert.Equal(4, model.DraftWordCount);
        Assert.Equal(18, model.DraftCharCount);

        model.CreateNewNote();
        var second = model.SelectedNoteId!;
        Assert.NotEqual(first, second);
        Assert.True(model.SelectAdjacentNote(1));
        Assert.Equal(first, model.SelectedNoteId);
        Assert.True(model.SelectAdjacentNote(-1));
        Assert.Equal(second, model.SelectedNoteId);

        model.ShowTab(NotesTab.Tasks);
        model.SetQuickAddText("Alpha task");
        model.AddTaskFromQuickAdd();
        var alpha = model.FocusedTaskId!;
        model.SetQuickAddText("Beta task");
        model.AddTaskFromQuickAdd();
        Assert.NotEqual(alpha, model.FocusedTaskId);

        Assert.True(model.SelectAdjacentTask(1));
        Assert.Equal(alpha, model.FocusedTaskId);
        Assert.True(model.ToggleFocusedTask());
        Assert.True(model.Tasks.Single(t => t.Id == alpha).IsCompleted);

        model.CycleFilter(1);
        Assert.Equal(TaskFilter.Completed, model.Filter);
        Assert.True(model.DeleteFocusedTask());
        Assert.DoesNotContain(model.Tasks, t => t.Id == alpha);
    }

    [Fact]
    public void AlwaysOnTopStartsOnAndReportsEachFlip()
    {
        using var rig = new Rig("on-top");
        var seen = new List<bool>();
        rig.Model.AlwaysOnTopChanged += seen.Add;
        Assert.True(rig.Model.IsAlwaysOnTop);
        Assert.Null(NotesKeys.Run(NotesCommand.PinWindow, rig.Model));
        rig.Model.SetAlwaysOnTop(false);
        rig.Model.ToggleAlwaysOnTop();
        Assert.Equal([false, true], seen);
    }

    [Theory]
    [InlineData(NotesKey.One, true, false, false, false, NotesCommand.ShowNotes)]
    [InlineData(NotesKey.Two, true, false, false, false, NotesCommand.ShowTasks)]
    [InlineData(NotesKey.N, true, false, false, false, NotesCommand.New)]
    [InlineData(NotesKey.P, true, false, false, false, NotesCommand.TogglePreview)]
    [InlineData(NotesKey.P, true, true, false, false, NotesCommand.PinNote)]
    [InlineData(NotesKey.T, true, true, false, false, NotesCommand.PinWindow)]
    [InlineData(NotesKey.E, true, true, false, false, NotesCommand.Export)]
    [InlineData(NotesKey.Backslash, true, false, false, false, NotesCommand.ToggleSidebar)]
    [InlineData(NotesKey.OpenBracket, true, false, false, false, NotesCommand.Previous)]
    [InlineData(NotesKey.CloseBracket, true, true, false, false, NotesCommand.NextFilter)]
    [InlineData(NotesKey.Up, false, false, true, false, NotesCommand.Previous)]
    [InlineData(NotesKey.Down, false, false, true, false, NotesCommand.Next)]
    [InlineData(NotesKey.Enter, true, false, false, false, NotesCommand.ToggleTask)]
    [InlineData(NotesKey.Delete, true, false, false, false, NotesCommand.Delete)]
    [InlineData(NotesKey.Delete, true, false, false, true, NotesCommand.None)]
    [InlineData(NotesKey.N, false, false, false, false, NotesCommand.None)]
    [InlineData(NotesKey.Up, true, false, true, false, NotesCommand.None)]
    public void ChordsMapLikeTheMac(NotesKey key, bool control, bool shift, bool alt, bool fieldHasText, NotesCommand expected) =>
        Assert.Equal(expected, NotesKeys.Decide(new NotesChord(key, control, shift, alt), fieldHasText));

    [Fact]
    public void EscapeStepsBackOneLevel()
    {
        using var rig = new Rig("escape");
        var model = rig.Model;
        rig.Open("new");
        Assert.Equal(NotesFocus.Title, NotesKeys.InitialFocus(model));
        model.SetSearchQuery("x");
        Assert.Equal(NotesFocus.Search, NotesKeys.Escape(model, NotesFocus.Search));
        Assert.Equal("", model.SearchQuery);
        Assert.Equal(NotesFocus.Editor, NotesKeys.Escape(model, NotesFocus.Search));
        model.ToggleEditorMode();
        Assert.Equal(NotesFocus.Editor, NotesKeys.Escape(model, NotesFocus.None));
        Assert.Equal(NoteEditorMode.Edit, model.EditorMode);
        Assert.Null(NotesKeys.Escape(model, NotesFocus.Editor));

        model.ShowTab(NotesTab.Tasks);
        model.SetQuickAddText("draft");
        var redraws = 0;
        model.Changed += () => redraws++;
        Assert.Equal(NotesFocus.QuickAdd, NotesKeys.Escape(model, NotesFocus.QuickAdd));
        Assert.Equal("", model.QuickAddText);
        // The window redraws, so the cleared line is seen at once and not on the next unrelated change.
        Assert.True(redraws > 0);
    }

    [Fact]
    public void CarriageReturnsFromTheEditorNeverDirtyANote()
    {
        using var rig = new Rig("line-feeds");
        var model = rig.Model;
        rig.Open("new");
        model.UpdateDraftBody("a\nb");
        model.UpdateDraftTitle("Plan");
        model.FlushAutosave();
        Assert.False(model.IsDirty);
        model.UpdateDraftBody("a\rb");
        model.UpdateDraftBody("a\r\nb");
        Assert.False(model.IsDirty);
        model.UpdateDraftBody("a\r\nb\rc");
        Assert.True(model.IsDirty);
        Assert.Equal("a\nb\nc", model.DraftBody);
        model.FlushAutosave();
        Assert.Equal("a\nb\nc", rig.Notes.NotesList().Single(n => n.Id == model.SelectedNoteId).Body);
    }

    [Theory]
    [InlineData("Plan ", "Plan", true, false)]
    [InlineData("Plan ", "Plan", false, true)]
    [InlineData(" Plan", "Plan", true, false)]
    [InlineData("a\rb", "a\nb", false, false)]
    [InlineData("a\r\nb", "a\nb", true, false)]
    [InlineData("Plan", "Other", true, true)]
    [InlineData("draft", "", true, true)]
    [InlineData("  ", "", true, false)]
    [InlineData("  ", "", false, true)]
    public void AFocusedFieldKeepsTextThatOnlyTheSaveTrims(string shown, string value, bool isFocused, bool needsRewrite) =>
        Assert.Equal(needsRewrite, NotesText.NeedsRewrite(shown, value, isFocused));

    [Theory]
    [InlineData(3, 2, 10, 3, 2)]
    [InlineData(8, 5, 10, 8, 2)]
    [InlineData(12, 4, 10, 10, 0)]
    [InlineData(-1, 1, 10, 0, 1)]
    public void ARewriteKeepsTheSelectionInsideTheText(int start, int length, int textLength, int keptStart, int keptLength) =>
        Assert.Equal((keptStart, keptLength), NotesText.KeptSelection(start, length, textLength));

    [Fact]
    public void CoreFailuresBecomeTheMacsStatusLines()
    {
        var model = new NotesWindowModel(new NotesWindowDeps(new FailingNotes(), new FakeTimers(), () => _fixed, (_, _) => Task.FromResult(false)));
        model.Reload();
        Assert.Equal("Could not load notes or tasks.", model.StatusMessage);
        model.CreateNewNote();
        Assert.Equal("Could not create note.", model.StatusMessage);
        model.SetQuickAddText("x");
        model.AddTaskFromQuickAdd();
        Assert.Equal("Could not add task.", model.StatusMessage);
        model.DismissStatus();
        Assert.Null(model.StatusMessage);
    }

    [Theory]
    [InlineData("", "untitled-note.md")]
    [InlineData("a:b?c", "a-b-c.md")]
    [InlineData("plan.md", "plan.md")]
    public void SuggestedFilenames(string title, string expected) => Assert.Equal(expected, NotesText.SuggestedFilename(title));

    [Fact]
    public void PreviewBlocksCoverEveryKind()
    {
        var blocks = NotesText.Blocks("# A\n## B\n### C\n- d\n* e\n> f\n```\ncode\n```\n\nplain");
        Assert.Equal(
            [MarkdownBlockKind.Heading1, MarkdownBlockKind.Heading2, MarkdownBlockKind.Heading3, MarkdownBlockKind.Bullet,
                MarkdownBlockKind.Bullet, MarkdownBlockKind.Quote, MarkdownBlockKind.Code, MarkdownBlockKind.Paragraph],
            blocks.Select(b => b.Kind));
        Assert.Equal("code", blocks[6].Text);
        Assert.Equal(MarkdownBlockKind.Code, NotesText.Blocks("```\nopen fence").Single().Kind);
    }

    private sealed class FailingNotes : INotesCore
    {
        private static FlashException Fail() => new(FlashErrorKind.NotFound, "fake", "");

        public IReadOnlyList<FlashNoteItem> NotesList() => throw Fail();

        public string NotesSave(NoteDraft draft) => throw Fail();

        public void NotesDelete(string id) => throw Fail();

        public string NotesExportMarkdown(string id) => throw Fail();

        public IReadOnlyList<FlashTaskItem> TasksList() => throw Fail();

        public string TasksSave(TaskDraft draft) => throw Fail();

        public bool TasksToggle(string id) => throw Fail();

        public void TasksDelete(string id) => throw Fail();
    }
}
