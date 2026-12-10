using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

/// <summary>The command list and the row action lists through the wrapper. Only kinds, picks, shortcuts and
/// item keys are compared, never titles, so the tests hold on Windows and macOS alike.</summary>
public sealed class ActionsTests
{
    [Fact]
    public unsafe void RecordSizesMatchTheHeader()
    {
        Assert.Equal(36, sizeof(Native.FlashRowActionRecord));
        Assert.Equal(32, sizeof(Native.FlashCommandRecord));
        Assert.Equal(7u, (uint)Native.FlashListKind.Commands);
        Assert.Equal(8u, (uint)Native.FlashListKind.RowActions);
        Assert.Equal((uint)Native.FlashRowActionKind.Activate, (uint)RowActionKind.Activate);
        Assert.Equal((uint)Native.FlashRowActionKind.DismissWhatsNew, (uint)RowActionKind.DismissWhatsNew);
        Assert.Equal((uint)Native.FlashRowActionKind.DeleteClip, (uint)RowActionKind.DeleteClip);
        Assert.Equal((uint)Native.FlashRowActionKind.QuickLook, (uint)RowActionKind.QuickLook);
        Assert.Equal((uint)Native.FlashRowActionKind.CopyPath, (uint)RowActionKind.CopyPath);
    }

    [Fact]
    public unsafe void SecondVersionSizesMatchTheHeader()
    {
        Assert.Equal(104, sizeof(Native.FlashAppRecordV2));
        Assert.Equal(52, sizeof(Native.FlashRowActionRecordV2));
        Assert.Equal(16, sizeof(Native.FlashShortcutRecord));
        Assert.Equal(9u, (uint)Native.FlashListKind.Shortcuts);
        Assert.Equal(2u, Native.NativeMethods.FLASH_ROW_ACTION_FLAG_DESTRUCTIVE);
    }

    [Fact]
    public void RowActionsMarkDeleteDestructive()
    {
        using var f = new ClipFixture("actions-destructive");
        f.Copy("a destructive clip");
        f.Core.Flush(TimeSpan.FromSeconds(5));
        using var block = f.Browse();
        var list = f.Core.RowActions(block.QueryNo, block.BlockNo, 0);
        Assert.Equal([false, false, true], list.Select(a => a.Destructive));
        Assert.Equal(RowActionKind.DeleteClip, list[2].Kind);
        // The paste names the front app through the core's template; the plain words stay for no name.
        Assert.Equal("Paste to Notepad", list[0].TitleFor("Notepad"));
        Assert.Equal("Paste to Notepad", list[0].FooterFor("Notepad"));
        Assert.Equal(list[0].Title, list[0].TitleFor(null));
        Assert.Equal("Paste to {app} Studio", list[0].TitleFor("{app} Studio"));
        Assert.Empty(list[1].TitleWithApp);
    }

    [Fact]
    public void AppWithoutRevealPathHasNoAlternate()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("actions-no-reveal", events);
        core.AppsSync([new AppRecord("com.example.Packaged", "Packaged Tool", [], "com.example.Packaged", "", 0)]);
        var (n, rows) = CommandsTests.Rows(core, events, "packaged tool");
        var row = (uint)rows.FindIndex(r => r.Title == "Packaged Tool");
        var list = core.RowActions(n.QueryNo, n.BlockNo, row);
        Assert.DoesNotContain(list, a => a.Pick == Pick.Alternate);
        Assert.Equal(
            new FlashAction(FlashActionKind.OpenApp, "com.example.Packaged"),
            core.Activate(n.QueryNo, n.BlockNo, row, Pick.Alternate));

        core.AppsSync(CommandsTests.SixApps);
        var (s, found) = CommandsTests.Rows(core, events, "safari");
        Assert.Equal(
            new FlashAction(FlashActionKind.RevealFile, "/Applications/Safari.app"),
            core.Activate(s.QueryNo, s.BlockNo, (uint)found.FindIndex(r => r.Title == "Safari"), Pick.Alternate));
    }

    [Fact]
    public void ShortcutsUseThisOsCombos()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("actions-shortcuts", events);
        var list = core.RowActionShortcuts();
        var combos = list.Select(s => s.Combo).ToList();
        Assert.Equal(combos.Order(StringComparer.Ordinal), combos);
        Assert.Equal(combos.Count, combos.Distinct().Count());
        Assert.All(list, s => Assert.True(s.Shortcut.Primary || s.Shortcut.Shift || s.Shortcut.Alt));
        Assert.Contains(OperatingSystem.IsWindows() ? "ctrl+Enter" : "cmd+Enter", combos);
        Assert.Contains(OperatingSystem.IsWindows() ? "ctrl+shift+KeyP" : "shift+cmd+KeyP", combos);
        var pin = list.Single(s => s.Combo == (OperatingSystem.IsWindows() ? "ctrl+shift+KeyP" : "shift+cmd+KeyP"));
        Assert.Equal(new Shortcut('P', true, true, false), pin.Shortcut);
    }

    [Fact]
    public void RowActionsForAnAppRow()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("actions-app", events);
        var (n, rows) = CommandsTests.Rows(core, events, "safari");
        var list = core.RowActions(n.QueryNo, n.BlockNo, (uint)rows.FindIndex(r => r.Title == "Safari"));
        Assert.Equal(
            [RowActionKind.Activate, RowActionKind.Activate, RowActionKind.Pin, RowActionKind.AddAlias,
                RowActionKind.SetHotkey, RowActionKind.CopyName],
            list.Select(a => a.Kind));
        Assert.Equal([Pick.Primary, Pick.Alternate], list.Take(2).Select(a => a.Pick));
        Assert.Equal(new Shortcut(1, false, false, false), list[0].Shortcut);
        Assert.Equal(new Shortcut(1, true, false, false), list[1].Shortcut);
        Assert.Equal(new Shortcut('P', true, true, false), list[2].Shortcut);
        Assert.Equal('P', list[2].Shortcut?.Letter);
        Assert.Null(list[3].Shortcut);
        Assert.All(list, a => Assert.NotEmpty(a.Title));
        Assert.NotEmpty(list[0].Footer);
        Assert.Empty(list[2].Footer);

        core.SetPin("apps:com.apple.Safari");
        var pinned = core.RowActions(n.QueryNo, n.BlockNo, (uint)rows.FindIndex(r => r.Title == "Safari"));
        Assert.Equal(RowActionKind.Unpin, pinned[2].Kind);

        var (_, _) = CommandsTests.Rows(core, events, "slack");
        var stale = Assert.Throws<FlashException>(() => core.RowActions(n.QueryNo, n.BlockNo, 0));
        Assert.Equal(FlashErrorKind.NotFound, stale.Kind);
    }

    [Fact]
    public void CommandListHasEveryCommand()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("actions-commands", events);
        var list = core.CommandList();
        Assert.Equal(15, list.Count);
        Assert.Equal("commands:system.lock", list[0].ItemKey);
        Assert.Equal("commands:clipboard.history", list[3].ItemKey);
        Assert.Equal("commands:flash.reload_apps", list[13].ItemKey);
        Assert.Equal("commands:files.search", list[14].ItemKey);
        Assert.All(list, c => Assert.Equal($"commands:{c.IconKey}", c.ItemKey));
        Assert.All(list, c => Assert.NotEmpty(c.Title));
        Assert.NotEmpty(list.Single(c => c.IconKey == "flash.whats_new").Accessory);
    }
}
