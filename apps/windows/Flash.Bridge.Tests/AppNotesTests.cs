using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class AppNotesTests
{
    private const int Today = 20_500;
    private const uint NowMin = 720;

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

    private static void WaitForStale(BlockingCollection<FlashEvent> queue)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            Assert.True(left > TimeSpan.Zero, "no ResultsStaleEvent within 5 s");
            if (queue.TryTake(out var ev, left))
            {
                if (ev is ResultsStaleEvent)
                {
                    return;
                }
                if (ev is ResultsEvent results)
                {
                    results.Block.Dispose();
                }
            }
        }
    }

    [Fact]
    public unsafe void AppNoteConstantsAndLayoutMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTES, (ulong)CoreFeatures2.AppNotes);
        Assert.Equal(2UL, (ulong)CoreFeatures2.AppNotes);
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTE_CREATE, (ulong)CoreFeatures2.AppNoteCreate);
        Assert.Equal(4UL, (ulong)CoreFeatures2.AppNoteCreate);
        Assert.Equal((uint)FlashScope.AppNotes, (uint)SearchScope.AppNotes);
        Assert.Equal(44u, (uint)SearchScope.AppNotes);
        Assert.Equal((uint)FlashScope.AppNoteCreate, (uint)SearchScope.AppNoteCreate);
        Assert.Equal(45u, (uint)SearchScope.AppNoteCreate);
        Assert.Equal(46, (int)FlashRecordKind.AppNote);
        Assert.Equal(56, (int)NativeMethods.FLASH_PLUGIN_APP_NOTES);
        Assert.Equal(57, (int)NativeMethods.FLASH_PLUGIN_APP_NOTES_TAIL);
        Assert.Equal(73, (int)Flash.Core.FlashActionKind.ShowAppNote);
        Assert.Equal(74, (int)Flash.Core.FlashActionKind.CreateAppNote);
        Assert.Equal(56, Unsafe.SizeOf<FlashAppNoteRecord>());
        Assert.Equal(56, Unsafe.SizeOf<FlashAppNoteFeed>());
        Assert.Equal(50_000U, NativeMethods.FLASH_APP_NOTE_MAX_COUNT);
        Assert.Equal(1024U, NativeMethods.FLASH_APP_NOTE_MAX_TEXT_BYTES);
        Assert.Equal(512U, NativeMethods.FLASH_APP_NOTE_MAX_LIST_BYTES);
        Assert.Equal(32U, NativeMethods.FLASH_APP_NOTE_MAX_TOKEN_BYTES);
        Assert.Equal(36_525, NativeMethods.FLASH_APP_NOTE_MAX_DAY_DISTANCE);
        Assert.Equal(1, NativeMethods.FLASH_APP_NOTE_FLAG_LOCKED);
    }

    [Fact]
    public void CreateBitWithoutNotesBitFailsCoreInit()
    {
        using var dir = new Scratch("app-notes-bad-bits");
        var ex = Assert.Throws<FlashException>(() =>
            new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features2 = CoreFeatures2.AppNoteCreate }));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
    }

    [Fact]
    public void SetAppNotesSearchActivateAndValidate()
    {
        using var dir = new Scratch("app-notes-bridge");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.AppNotes | CoreFeatures2.AppNoteCreate });
        core.SetSetting("app_notes.enabled", "true");

        core.SetAppNotes(AppNoteFeed.Empty);
        core.SetAppNotes(new AppNoteFeed(
            Today,
            NowMin,
            "Inbox",
            [
                new AppNoteRecord("n.2", "Yesterday idea", "Archive", Today - 1, 600, IsLocked: false),
                new AppNoteRecord("n.1", "Vault keys", "Security", Today, (ushort)900, IsLocked: true),
            ]));
        WaitForStale(queue);

        var qBrowse = core.Search("", scope: SearchScope.AppNotes);
        using (var bBrowse = WaitForBlock(queue, qBrowse))
        {
            Assert.Equal(2, bBrowse.Count);
            Assert.Equal("Vault keys", bBrowse.Record(0).Title);
            Assert.Equal("Security \u00B7 Today 15:00 \u00B7 Locked", bBrowse.Record(0).Subtitle);
            Assert.Equal("app_notes.locked", bBrowse.Record(0).IconKey);
        }

        var qTyped = core.Search("keys", scope: SearchScope.AppNotes);
        using (var bTyped = WaitForBlock(queue, qTyped))
        {
            Assert.Equal(2, bTyped.Count);
            var show = core.Activate(qTyped, bTyped.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.ShowAppNote, show.Kind);
            Assert.Equal("n.1", show.Argument);
            var copy = core.Activate(qTyped, bTyped.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Flash.Core.FlashActionKind.CopyText, copy.Kind);
            Assert.Equal("Vault keys", copy.Argument);
            var create = core.Activate(qTyped, bTyped.BlockNo, 1, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.CreateAppNote, create.Kind);
            Assert.Equal("keys", create.Argument);
        }

        core.SetAppNotes(AppNoteFeed.Empty);
        var qAfter = core.Search("", scope: SearchScope.AppNotes);
        using (var bAfter = WaitForBlock(queue, qAfter))
        {
            Assert.Equal(0, bAfter.Count);
        }

        Assert.Throws<FlashException>(() => core.SetAppNotes(new AppNoteFeed(
            Today,
            NowMin,
            "Notes",
            [new AppNoteRecord("BAD", "x")])));
    }
}
