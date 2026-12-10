using Flash.Kit.Shell;

namespace Flash.Kit.Tests;

public sealed class TrayTests
{
    private static string[] Titles(IReadOnlyList<TrayMenuItem> items) =>
        items.Select(i => i.Title ?? "-").ToArray();

    [Fact]
    public void TrayMenuItemsForEachState()
    {
        var normal = TrayMenuModel.Items("Alt+Space", null, null);
        Assert.Equal(["Open Flash (Alt+Space)", "Welcome to Flash…", "Settings…", "-", "Quick Screenshot & Annotate", "-", "Open Settings Folder", "Open Log Folder", "Quit Flash"], Titles(normal));
        Assert.Equal([true, true, true, false, true, false, true, true, true], normal.Select(i => i.Enabled).ToArray());
        Assert.Equal(TrayCommand.QuickCapture, normal[4].Command);

        var taken = TrayMenuModel.Items(null, "Alt+Space is used by another app. Choose another shortcut.", null);
        Assert.Equal(["Open Flash", "Welcome to Flash…", "Settings…", "Alt+Space is used by another app. Choose another shortcut.", "-", "Quick Screenshot & Annotate", "-", "Open Settings Folder", "Open Log Folder", "Quit Flash"], Titles(taken));
        Assert.False(taken[3].Enabled);
        Assert.Equal([TrayCommand.OpenFlash, TrayCommand.Welcome, TrayCommand.Settings], taken.Take(3).Select(i => i.Command));

        var coreFailed = TrayMenuModel.Items(null, "Flash could not start: x", null);
        Assert.Equal("Flash could not start: x", coreFailed[3].Title);
        Assert.Equal(TrayCommand.Quit, coreFailed[^1].Command);
        Assert.Equal(TrayCommand.OpenLogFolder, coreFailed[^2].Command);

        var note = TrayMenuModel.Items("Alt+Space", "status", "PowerToys Run also uses Alt+Space. Choose another shortcut in one of them.");
        Assert.Equal(["Open Flash (Alt+Space)", "Welcome to Flash…", "Settings…", "status", "PowerToys Run also uses Alt+Space. Choose another shortcut in one of them.", "-", "Quick Screenshot & Annotate", "-", "Open Settings Folder", "Open Log Folder", "Quit Flash"], Titles(note));
        foreach (var items in new[] { normal, taken, coreFailed, note })
        {
            var titles = Titles(items).ToList();
            Assert.True(titles.IndexOf("Open Settings Folder") + 1 == titles.IndexOf("Open Log Folder"));
        }
    }

    [Fact]
    public void ExpandSnippetsSitsAfterOpenFlashAndShowsTheSetting()
    {
        var on = TrayMenuModel.Items("Alt+Space", null, null, expandOn: true);
        Assert.Equal(["Open Flash (Alt+Space)", "Expand Snippets", "Welcome to Flash…", "Settings…", "-", "Quick Screenshot & Annotate", "-", "Open Settings Folder", "Open Log Folder", "Quit Flash"], Titles(on));
        Assert.Equal(TrayCommand.ExpandSnippets, on[1].Command);
        Assert.True(on[1].Checked);
        Assert.False(TrayMenuModel.Items("Alt+Space", null, null, expandOn: false)[1].Checked);
        // Without a core there is no setting to show.
        Assert.DoesNotContain("Expand Snippets", Titles(TrayMenuModel.Items("Alt+Space", null, null)));
    }

    [Fact]
    public void AnAmpersandInATitleIsDrawnNotTakenAsAnAccessKey()
    {
        var capture = TrayMenuModel.Items("Alt+Space", null, null).Single(i => i.Command == TrayCommand.QuickCapture);
        Assert.Equal("Quick Screenshot & Annotate", capture.Title);
        Assert.Equal("Quick Screenshot && Annotate", capture.MenuText);
        Assert.Equal("Open Flash (Alt+Space)", TrayMenuModel.Items("Alt+Space", null, null)[0].MenuText);
        Assert.Null(new TrayMenuItem(null, TrayCommand.None, false).MenuText);
    }

    [Fact]
    public void TrayIsReAddedOnTaskbarCreated()
    {
        var shell = new FakeTray();
        var tray = new TrayController(shell);
        Assert.Equal(0, tray.Start(taskbarIsLight: false));
        Assert.Equal(0, tray.OnTaskbarCreated(taskbarIsLight: false));
        Assert.Equal(["load ForDarkTaskbar", "add", "version", "load ForDarkTaskbar", "delete", "add", "version"], shell.Calls);
    }

    [Fact]
    public void TrayGlyphFollowsTheTaskbarTheme()
    {
        var shell = new FakeTray();
        var tray = new TrayController(shell);
        _ = tray.Start(taskbarIsLight: true);
        tray.OnThemeChanged(taskbarIsLight: true);
        tray.OnThemeChanged(taskbarIsLight: false);
        Assert.Equal(TrayGlyph.ForDarkTaskbar, tray.Glyph);
        Assert.Equal(["load ForLightTaskbar", "add", "version", "load ForDarkTaskbar", "modify"], shell.Calls);
    }

    [Fact]
    public void FailedAddIsNotVersionedAndNotDeletedOnQuit()
    {
        var shell = new FakeTray { AddResult = 5 };
        var tray = new TrayController(shell);
        Assert.Equal(5, tray.Start(taskbarIsLight: true));
        tray.Stop();
        Assert.Equal(["load ForLightTaskbar", "add"], shell.Calls);
    }
}
