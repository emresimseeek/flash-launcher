using Flash.Kit.Settings;

namespace Flash.Kit.Tests;

/// <summary>The settings window's back and forward history and its grouped sidebar.</summary>
public sealed class SettingsNavigationTests
{
    [Fact]
    public void NothingLiesBehindOrAheadOfTheFirstPage()
    {
        var history = new SettingsHistory();
        history.Visit("general");
        Assert.Equal("general", history.Current);
        Assert.False(history.CanGoBack);
        Assert.False(history.CanGoForward);
        Assert.Null(history.Back());
        Assert.Null(history.Forward());
        Assert.Equal("general", history.Current);
    }

    [Fact]
    public void BackAndForwardRetraceThePagesShown()
    {
        var history = Visited("general", "ai", "plugins");
        Assert.Equal("ai", history.Back());
        Assert.Equal("general", history.Back());
        Assert.False(history.CanGoBack);
        Assert.True(history.CanGoForward);
        Assert.Equal("ai", history.Forward());
        Assert.Equal("plugins", history.Forward());
        Assert.False(history.CanGoForward);
        Assert.Equal("plugins", history.Current);
    }

    [Fact]
    public void ShowingANewPageForgetsWhatLayAhead()
    {
        var history = Visited("general", "ai", "plugins");
        _ = history.Back();
        history.Visit("files");
        Assert.False(history.CanGoForward);
        Assert.Equal("ai", history.Back());
        Assert.Equal("general", history.Back());
    }

    [Fact]
    public void ShowingTheCurrentPageAgainIsNoStep()
    {
        var history = Visited("general", "ai", "ai", "ai");
        Assert.Equal("general", history.Back());
        Assert.False(history.CanGoBack);
    }

    [Fact]
    public void AVisitThatFollowsAStepIsNoStepWhenItNamesTheSamePage()
    {
        // The window shows the page a step returned, which visits it again; that must not push anything.
        var history = Visited("general", "ai");
        var back = history.Back();
        history.Visit(back!);
        Assert.True(history.CanGoForward);
        Assert.False(history.CanGoBack);
        Assert.Equal("ai", history.Forward());
    }

    [Fact]
    public void ReturningToAPageAlreadyBehindKeepsBothSteps()
    {
        var history = Visited("general", "ai", "general");
        Assert.Equal("ai", history.Back());
        Assert.Equal("general", history.Back());
        Assert.False(history.CanGoBack);
    }

    [Fact]
    public void TheOldestStepIsDroppedPastTheCapacity()
    {
        var history = new SettingsHistory(capacity: 3);
        foreach (var id in new[] { "a", "b", "c", "d", "e" })
        {
            history.Visit(id);
        }
        Assert.Equal("d", history.Back());
        Assert.Equal("c", history.Back());
        Assert.Equal("b", history.Back());
        Assert.False(history.CanGoBack);
        Assert.Null(history.Back());
        Assert.Equal("b", history.Current);
    }

    [Fact]
    public void ACapacityBelowOneIsRefused() =>
        Assert.Throws<ArgumentOutOfRangeException>(() => new SettingsHistory(capacity: 0));

    [Fact]
    public void ResetForgetsEveryStepAndTheCurrentPage()
    {
        var history = Visited("general", "ai", "plugins");
        _ = history.Back();
        history.Reset();
        Assert.Null(history.Current);
        Assert.False(history.CanGoBack);
        Assert.False(history.CanGoForward);
        history.Visit("files");
        Assert.False(history.CanGoBack);
    }

    [Fact]
    public void ChangedIsRaisedForEachStepButNotForANoOp()
    {
        var history = new SettingsHistory();
        var raised = 0;
        history.Changed += () => raised++;
        history.Visit("general");
        history.Visit("general");
        history.Visit("ai");
        _ = history.Back();
        _ = history.Back();
        Assert.Equal(3, raised);
    }

    [Fact]
    public void TheSidebarListsEachGroupsLabelThenItsPagesInGroupOrder()
    {
        var entries = new[]
        {
            Entry("general", SettingsGroups.General),
            Entry("advanced", SettingsGroups.System),
            Entry("ai", SettingsGroups.Intelligence),
            Entry("clipboard", SettingsGroups.Productivity),
            Entry("commands", SettingsGroups.General),
            Entry("plugins", SettingsGroups.Ecosystem),
            Entry("dictation", SettingsGroups.Intelligence),
        };
        var lines = SettingsSidebarLayout.Build(entries).Select(Describe).ToArray();
        Assert.Equal(
            ["[General]", "general", "commands", "[Intelligence]", "ai", "dictation", "[Productivity]", "clipboard",
                "[Ecosystem]", "plugins", "[System]", "advanced"],
            lines);
    }

    [Fact]
    public void AGroupWithoutPagesHasNoLabel()
    {
        var lines = SettingsSidebarLayout.Build([Entry("general", SettingsGroups.General), Entry("advanced", SettingsGroups.System)]);
        Assert.Equal(["[General]", "general", "[System]", "advanced"], lines.Select(Describe));
    }

    [Fact]
    public void AnUnknownGroupFollowsTheKnownOnesInRegistrationOrder()
    {
        var lines = SettingsSidebarLayout.Build(
        [
            Entry("lab", "Labs"),
            Entry("general", SettingsGroups.General),
            Entry("extra", "Extras"),
            Entry("lab2", "Labs"),
        ]);
        Assert.Equal(["[General]", "general", "[Labs]", "lab", "lab2", "[Extras]", "extra"], lines.Select(Describe));
    }

    [Fact]
    public void EveryRegisteredPageAppearsExactlyOnceAsAPage()
    {
        var entries = new[]
        {
            Entry("general", SettingsGroups.General),
            Entry("advanced", SettingsGroups.System),
            Entry("ai", SettingsGroups.Intelligence),
            Entry("lab", "Labs"),
        };
        var pages = SettingsSidebarLayout.Pages(SettingsSidebarLayout.Build(entries));
        Assert.Equal(entries.Length, pages.Count);
        Assert.Equal(entries.Select(e => e.Id).Order(), pages.Select(e => e.Id).Order());
        Assert.All(SettingsSidebarLayout.Build(entries).Where(s => s.IsHeader), s => Assert.Null(s.Entry));
    }

    [Fact]
    public void APageWithoutAGroupSitsUnderGeneral()
    {
        var entry = new SettingsPageEntry("x", "X", "Setting", _ => new NoModel(), [], (_, _) => new object());
        Assert.Equal(SettingsGroups.General, entry.Group);
        Assert.Null(entry.Description);
    }

    [Fact]
    public void AppearanceAndDesktopShellSitDirectlyUnderGeneralInSidebarOrder()
    {
        var entries = new[]
        {
            Entry(SettingsTarget.GeneralPage, SettingsGroups.General),
            Entry(SettingsTarget.AppearancePage, SettingsGroups.General),
            Entry(SettingsTarget.DesktopShellPage, SettingsGroups.General),
            Entry(SettingsTarget.CommandsPage, SettingsGroups.General),
            Entry(SettingsTarget.ThemeStudioPage, SettingsGroups.General),
            Entry(SettingsTarget.WidgetsPage, SettingsGroups.General),
        };
        var lines = SettingsSidebarLayout.Build(entries).Select(Describe).ToArray();
        Assert.Equal(
            ["[General]", "general", "appearance", "desktop_shell", "commands", "theme_studio", "widgets"],
            lines);
    }

    [Fact]
    public void DesktopShellPageModelTracksLiveSessionChangesAndUnsubscribesOnDispose()
    {
        var core = new SettingsCore();
        var session = new Flash.Kit.DesktopShell.DesktopShellSession(new Flash.Kit.DesktopShell.InMemoryDesktopShellStore());
        var model = new Flash.Kit.Settings.Pages.DesktopShellPageModel(core, new Flash.Kit.Settings.Pages.SettingsServices { DesktopShell = session });
        var changes = 0;
        model.Changed += () => changes++;

        Assert.True(model.IsAvailable);
        session.SetDock(true);
        Assert.Equal(1, changes);

        model.Dispose();
        session.SetDock(false);
        Assert.Equal(1, changes);
    }

    [Fact]
    public void AppearancePageModelReadsAndWritesThemeAccentSizingAndDensity()
    {
        var core = new SettingsCore();
        var model = new Flash.Kit.Settings.Pages.AppearancePageModel(core, new Flash.Kit.Settings.Pages.SettingsServices());
        model.Reload();
        Assert.Equal("default", model.Theme);
        Assert.Equal("default", model.Accent);
        Assert.Equal("default", model.WindowSize);
        Assert.Equal("expanded", model.WindowMode);

        Assert.True(model.PickTheme("nord"));
        Assert.False(model.PickTheme("nord"));
        Assert.True(model.PickAccent("blue"));
        Assert.False(model.PickAccent("blue"));
        model.SetWindowSize("large");
        model.SetWindowMode("compact");
        model.Reload();

        Assert.Equal("nord", model.Theme);
        Assert.Equal("blue", model.Accent);
        Assert.Equal("large", model.WindowSize);
        Assert.Equal("compact", model.WindowMode);
    }

    [Fact]
    public void SidebarSearchFiltersByTitleDescriptionGroupAndKeywordsAndOmitsEmptyGroups()
    {
        var entries = new[]
        {
            Entry("general", SettingsGroups.General) with
            {
                Title = "General",
                Description = "Hotkey, startup, updates and launcher behavior.",
                Keywords = ["login", "escape", "suggestions"],
            },
            Entry("desktop_shell", SettingsGroups.General) with
            {
                Title = "Desktop Shell",
                Description = "Flash Dock, Top Bar and taskbar integration.",
                Keywords = ["dock", "magnification", "taskbar"],
            },
            Entry("ai", SettingsGroups.Intelligence) with
            {
                Title = "AI",
                Description = "Providers, models and chat defaults.",
                Keywords = ["ollama", "claude", "api key"],
            },
            Entry("clipboard", SettingsGroups.Productivity) with
            {
                Title = "Clipboard",
                Description = "History, retention and ignored apps.",
                Keywords = ["password", "encrypt"],
            },
        };

        // Blank query returns full grouped sidebar.
        Assert.Equal(4, SettingsSidebarLayout.Pages(SettingsSidebarLayout.Filter(entries, "   ")).Count);

        // Keyword match finds the right page and drops non-matching groups.
        var dockSlots = SettingsSidebarLayout.Filter(entries, "dock");
        Assert.Equal(["[General]", "desktop_shell"], dockSlots.Select(Describe));
        Assert.Equal("desktop_shell", SettingsSidebarLayout.FirstPage(dockSlots)?.Id);

        // Multi-term match across title + keyword (case-insensitive).
        var aiSlots = SettingsSidebarLayout.Filter(entries, "OLLAMA models");
        Assert.Equal(["[Intelligence]", "ai"], aiSlots.Select(Describe));

        // Group name match returns every page in that group.
        var prodSlots = SettingsSidebarLayout.Filter(entries, "productivity");
        Assert.Equal(["[Productivity]", "clipboard"], prodSlots.Select(Describe));

        // Non-matching query returns empty list and null first page.
        var none = SettingsSidebarLayout.Filter(entries, "nonexistent_xyz");
        Assert.Empty(none);
        Assert.Null(SettingsSidebarLayout.FirstPage(none));
    }

    private static SettingsHistory Visited(params string[] ids)
    {
        var history = new SettingsHistory();
        foreach (var id in ids)
        {
            history.Visit(id);
        }
        return history;
    }

    private static SettingsPageEntry Entry(string id, string group) =>
        new(id, id, "Setting", _ => new NoModel(), [], (_, _) => new object()) { Group = group };

    private static string Describe(SettingsSidebarSlot slot) => slot.Entry is { } e ? e.Id : $"[{slot.Group}]";

    private sealed class NoModel : ISettingsPageModel
    {
        public event Action? Changed;

        public void Reload() => Changed?.Invoke();

        public void Dispose()
        {
        }
    }
}
