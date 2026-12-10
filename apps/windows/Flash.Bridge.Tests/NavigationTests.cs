using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class NavigationTests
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
    public void OpenWindowsFeedSearchAndRowActions()
    {
        using var dir = new Scratch("open-windows");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.OpenWindows });

        Assert.Equal((ulong)CoreFeatures.OpenWindows, NativeMethods.FLASH_CONFIG_FLAG_OPEN_WINDOWS);
        Assert.Equal(72, Marshal.SizeOf<FlashOpenWindowRecord>());

        core.SetOpenWindows(
        [
            new OpenWindowRecord(
                "w1",
                "Budget 2026",
                "Numbers",
                "com.apple.iWork.Numbers",
                OpenWindowFlags.CanMinimize | OpenWindowFlags.CanClose | OpenWindowFlags.CanFullScreen | OpenWindowFlags.CanMaximize | OpenWindowFlags.CanHideApp),
        ]);

        var qno = core.Search("", scope: SearchScope.OpenWindows);
        using var block = WaitForBlock(queue, qno);
        Assert.Equal(1, block.Count);
        var row = block.Record(0);
        Assert.Equal((ushort)FlashRecordKind.Window, row.Kind);
        Assert.Equal("Budget 2026", row.Title);
        Assert.Equal("Numbers", row.Subtitle);

        var actions = core.RowActions(qno, block.BlockNo, 0);
        var kinds = actions.Select(a => a.Kind).ToArray();
        Assert.Contains(RowActionKind.MinimizeWindow, kinds);
        Assert.Contains(RowActionKind.CloseWindow, kinds);
        if (OperatingSystem.IsWindows())
        {
            Assert.Contains(RowActionKind.MaximizeWindow, kinds);
        }
        else
        {
            Assert.Contains(RowActionKind.FullScreenWindow, kinds);
            Assert.Contains(RowActionKind.HideApp, kinds);
        }

        var act = core.Activate(qno, block.BlockNo, 0);
        Assert.Equal(Flash.Core.FlashActionKind.FocusWindow, act.Kind);
        Assert.Equal("w1", act.Argument);

        core.SetOpenWindows([]);
        while (queue.TryTake(out var leftover))
        {
            (leftover as ResultsEvent)?.Block.Dispose();
        }
    }

    [Fact]
    public void MenuItemsFeedSearchAndActivate()
    {
        using var dir = new Scratch("menu-items");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.MenuItems });

        Assert.Equal((ulong)CoreFeatures.MenuItems, NativeMethods.FLASH_CONFIG_FLAG_MENU_ITEMS);
        Assert.Equal(56, Marshal.SizeOf<FlashMenuItemRecord>());

        core.SetMenuItems(
            "com.apple.TextEdit",
            [
                new MenuItemRecord("m0", "Edit", Flags: MenuItemFlags.Submenu),
                new MenuItemRecord("m1", "Find", Parent: 0, Flags: MenuItemFlags.Submenu),
                new MenuItemRecord("m2", "Find\u2026", "\u2318F", Parent: 1, Flags: MenuItemFlags.Checked),
            ]);

        var qno = core.Search("edit find", scope: SearchScope.MenuItems);
        using var block = WaitForBlock(queue, qno);
        Assert.Equal(1, block.Count);
        var row = block.Record(0);
        Assert.Equal((ushort)FlashRecordKind.MenuItem, row.Kind);
        Assert.Equal("Find\u2026", row.Title);
        Assert.Equal("Edit \u203a Find", row.Subtitle);
        Assert.Equal("\u2713 \u2318F", row.Accessory);
        Assert.Equal("com.apple.TextEdit", row.IconKey);

        var act = core.Activate(qno, block.BlockNo, 0);
        Assert.Equal(Flash.Core.FlashActionKind.PressMenuItem, act.Kind);
        Assert.Equal("m2", act.Argument);

        core.SetMenuItems("", []);
        while (queue.TryTake(out var leftover))
        {
            (leftover as ResultsEvent)?.Block.Dispose();
        }
    }
}
