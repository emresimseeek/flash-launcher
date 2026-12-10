using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class NotesTests
{
    private static ResultBlock WaitForBlock(BlockingCollection<FlashEvent> queue, ulong queryNo)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            Assert.True(left > TimeSpan.Zero, "no ResultsEvent within 5 s");
            if (queue.TryTake(out var ev, left) && ev is ResultsEvent results)
            {
                if (results.Block.QueryNo == queryNo)
                {
                    return results.Block;
                }
                results.Block.Dispose();
            }
        }
    }

    [Fact]
    public void AbiConstantsAndStructSizesMatchBridge()
    {
        Assert.Equal(32UL, (ulong)CoreFeatures2.Notes);
        Assert.Equal(49u, (uint)SearchScope.FlashNotes);
        Assert.Equal(50u, (uint)SearchScope.FlashTasks);
        Assert.Equal(76u, (uint)Flash.Core.FlashActionKind.OpenFlashNotesWindow);
        Assert.Equal(77u, (uint)Flash.Core.FlashActionKind.QuickAddFlashTask);
        Assert.Equal(48, Unsafe.SizeOf<FlashNoteRecord>());
        Assert.Equal(56, Unsafe.SizeOf<FlashNoteInput>());
        Assert.Equal(64, Unsafe.SizeOf<FlashTaskRecord>());
        Assert.Equal(80, Unsafe.SizeOf<FlashTaskInput>());
    }

    [Fact]
    public void NotesAndTasksCrudExportAndScopesRoundTrip()
    {
        using var dir = new Scratch("notes-bridge-roundtrip");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.Notes });

        var noteId = core.NotesSave("Architecture Notes", "# Overview\nFast local notes", pinned: true);
        Assert.Equal(32, noteId.Length);

        var notes = core.NotesList();
        var note = Assert.Single(notes);
        Assert.Equal(noteId, note.Id);
        Assert.Equal("Architecture Notes", note.Title);
        Assert.True(note.IsPinned);

        var md = core.NotesExportMarkdown(noteId);
        Assert.Contains("title: \"Architecture Notes\"", md, StringComparison.Ordinal);
        Assert.Contains("# Overview\nFast local notes", md, StringComparison.Ordinal);

        var taskId = core.TasksSave(
            "Ship notes milestone",
            notes: "Verify bridge parity",
            priority: FlashTaskPriorityLevel.High,
            dueDate: "2026-12-08");
        Assert.Equal(32, taskId.Length);
        var active = core.TasksList(includeCompleted: false);
        var task = Assert.Single(active);
        Assert.Equal(FlashTaskPriorityLevel.High, task.Priority);

        Assert.True(core.TasksToggle(taskId));
        Assert.Empty(core.TasksList(includeCompleted: false));
        Assert.Single(core.TasksList(includeCompleted: true));

        var qNotes = core.Search("Overview", scope: SearchScope.FlashNotes);
        using (var block = WaitForBlock(queue, qNotes))
        {
            Assert.True(block.Count >= 2);
            Assert.Equal("Architecture Notes", block.Record(0).Title);
        }

        var qTasks = core.Search("buy milk !med 2026-12-09", scope: SearchScope.FlashTasks);
        string createdTaskId;
        using (var block = WaitForBlock(queue, qTasks))
        {
            var act = core.Activate(qTasks, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.QuickAddFlashTask, act.Kind);
            createdTaskId = act.Argument;
            Assert.Equal(32, createdTaskId.Length);
        }

        core.NotesDelete(noteId);
        Assert.Empty(core.NotesList());
        core.TasksDelete(taskId);
        core.TasksDelete(createdTaskId);
        Assert.Empty(core.TasksList(includeCompleted: true));
    }

    [Fact]
    public void NotesAndTasksRequireFeatureFlag()
    {
        using var dir = new Scratch("notes-bridge-off");
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = _ => { } });
        var ex = Assert.Throws<FlashException>(() => core.NotesList());
        Assert.Equal(FlashErrorKind.NotFound, ex.Kind);
        var scopeEx = Assert.Throws<FlashException>(() => core.Search("hello", scope: SearchScope.FlashNotes));
        Assert.Equal(FlashErrorKind.InvalidArgument, scopeEx.Kind);
    }
}
