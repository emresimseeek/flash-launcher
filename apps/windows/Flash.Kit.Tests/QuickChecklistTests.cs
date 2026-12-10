using Flash.Core;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class QuickChecklistTests
{
    private sealed class FakeDriver : IQuickChecklistDriver
    {
        public int Shows { get; private set; }
        public int Updates { get; private set; }
        public int Hides { get; private set; }

        public void ShowHud() => Shows++;

        public void UpdateHud() => Updates++;

        public void HideHud() => Hides++;
    }

    [Fact]
    public void CrudReorderMarkdownAndPrivacyLog_WorkEndToEnd()
    {
        var store = new InMemoryQuickChecklistStore();
        var model = new QuickChecklistModel(store);
        var driver = new FakeDriver();

        const string secretTask = "Rotate production API key before deploy";
        var first = model.Add(secretTask, driver);
        var second = model.Add("  Ship release notes\nwith summary  ", driver);
        Assert.NotNull(first);
        Assert.NotNull(second);
        Assert.Equal("Ship release notes with summary", second.Text);
        Assert.Equal(2, model.TotalCount);
        Assert.Equal(0, model.CompletedCount);

        Assert.True(model.Toggle(first.Id, driver));
        Assert.Equal(1, model.CompletedCount);
        Assert.Equal(0.5, model.ProgressFraction, 3);
        Assert.Equal("Checklist \u00B7 1/2", model.FormatHeader());

        // Reorder: move second up above first.
        Assert.True(model.MoveUp(second.Id, driver));
        Assert.Equal(second.Id, model.Items[0].Id);
        Assert.True(model.MoveDown(second.Id, driver));
        Assert.Equal(first.Id, model.Items[0].Id);

        var md = model.ExportMarkdown();
        Assert.Contains($"- [x] {secretTask}", md);
        Assert.Contains("- [ ] Ship release notes with summary", md);

        // Privacy rule: log line carries counts only, never task text.
        var log = model.FormatLogLine();
        Assert.Contains("quick_checklist shown=0 total=2 done=1", log);
        Assert.DoesNotContain("Rotate", log, StringComparison.OrdinalIgnoreCase);

        Assert.Equal(1, model.ClearCompleted(driver));
        Assert.Equal(1, model.TotalCount);

        Assert.True(model.Remove(second.Id, driver));
        Assert.Equal(0, model.TotalCount);
    }

    [Fact]
    public void Limits_Enforce32ItemsAnd160CharCap()
    {
        var model = new QuickChecklistModel(new InMemoryQuickChecklistStore());
        var longText = new string('x', 240);
        var added = model.Add(longText);
        Assert.NotNull(added);
        Assert.Equal(160, added.Text.Length);

        for (var i = 1; i < 35; i++)
        {
            _ = model.Add($"Task {i}");
        }
        Assert.Equal(QuickChecklistMetrics.MaxItems, model.TotalCount);
        Assert.Null(model.Add("Overflow task"));
    }

    [Fact]
    public void FileStore_AtomicRoundtripAndCorruptBackupPreservation()
    {
        var dir = Path.Combine(Path.GetTempPath(), $"flash-checklist-test-{Guid.NewGuid():N}");
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "quick-checklist.json");
            var store = new FileQuickChecklistStore(path);
            var model = new QuickChecklistModel(store);

            var item = model.Add("Verify MSIX build");
            Assert.NotNull(item);
            Assert.True(model.Toggle(item.Id));

            var reloaded = new QuickChecklistModel(new FileQuickChecklistStore(path));
            Assert.Equal(1, reloaded.TotalCount);
            Assert.Equal("Verify MSIX build", reloaded.Items[0].Text);
            Assert.True(reloaded.Items[0].IsDone);

            // Corrupt JSON is preserved in .corrupt without throwing or overwriting.
            File.WriteAllText(path, "{not valid json!!!");
            var corruptStore = new FileQuickChecklistStore(path);
            var recovered = corruptStore.Load();
            Assert.Empty(recovered);
            Assert.True(corruptStore.CorruptRecovered);
            Assert.True(File.Exists($"{path}.corrupt"));
            Assert.Equal("{not valid json!!!", File.ReadAllText($"{path}.corrupt"));
        }
        finally
        {
            if (Directory.Exists(dir))
            {
                Directory.Delete(dir, recursive: true);
            }
        }
    }

    [Fact]
    public void ActionsAndShutdown_MatchCtrlAltQAndHideHud()
    {
        var actions = QuickChecklistAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(new Shortcut('Q', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(QuickChecklistActionKind.ToggleHud, QuickChecklistAction.Match(actions[0]));
        Assert.Equal(QuickChecklistActionKind.CopyMarkdown, QuickChecklistAction.Match(actions[1]));
        Assert.Equal(QuickChecklistActionKind.ClearCompleted, QuickChecklistAction.Match(actions[2]));

        var model = new QuickChecklistModel(new InMemoryQuickChecklistStore());
        var driver = new FakeDriver();
        Assert.True(model.ToggleHud(driver));
        Assert.True(model.IsShown);
        Assert.Equal(1, driver.Shows);

        model.Shutdown(driver);
        Assert.False(model.IsShown);
        Assert.Equal(1, driver.Hides);
    }

    [Fact]
    public void Transient_read_error_preserves_file_and_save_io_exception_does_not_throw()
    {
        var dir = Path.Combine(Path.GetTempPath(), $"flash-checklist-lock-{Guid.NewGuid():N}");
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "quick-checklist.json");
            var writer = new FileQuickChecklistStore(path);
            writer.Save([new QuickChecklistItem("a", "Keep this task", false, DateTimeOffset.UtcNow)]);

            using (new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                var locked = new FileQuickChecklistStore(path);
                Assert.Empty(locked.Load());
                Assert.True(locked.LastLoadHadTransientError);
                locked.Save([]);
            }

            var reloaded = new FileQuickChecklistStore(path).Load();
            Assert.Single(reloaded);
            Assert.Equal("Keep this task", reloaded[0].Text);
        }
        finally
        {
            if (Directory.Exists(dir))
            {
                Directory.Delete(dir, recursive: true);
            }
        }

        var throwingModel = new QuickChecklistModel(new ThrowingChecklistStore());
        var added = throwingModel.Add("Should not crash");
        Assert.NotNull(added);
        Assert.NotNull(throwingModel.LastSaveError);
    }

    private sealed class ThrowingChecklistStore : IQuickChecklistStore
    {
        public IReadOnlyList<QuickChecklistItem> Load() => [];
        public void Save(IReadOnlyList<QuickChecklistItem> items) => throw new IOException("disk full");
    }
}
