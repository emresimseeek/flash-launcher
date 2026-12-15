using Flash.Core;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

public sealed class CalendarPageModelTests
{
    private static (CalendarPageModel Model, FakeCore Core, List<string> Opened) Make(bool enabled = false)
    {
        var core = new FakeCore { StoresSettings = true };
        if (enabled)
        {
            core.SettingValues["calendar.enabled"] = "true";
        }
        var opened = new List<string>();
        var model = new CalendarPageModel(core, () => opened.Add("window"), url => opened.Add(url.AbsoluteUri));
        model.Reload();
        return (model, core, opened);
    }

    private static CalendarAccountRecord Account(ulong id, CalendarAccountState state, string authorizeUrl = "") =>
        new(id, CalendarProvider.Google, state, default, 0, 0, "me@example.com", authorizeUrl, "");

    [Fact]
    public void OpeningTheWindowWhileOffTurnsTheCalendarOnFirst()
    {
        var (model, core, opened) = Make();
        model.OpenWindow();
        Assert.True(model.IsEnabled);
        Assert.Equal(["set calendar.enabled=true"], core.Calls);
        Assert.Equal(["window"], opened);
    }

    [Fact]
    public void RefreshWhileOffTurnsTheCalendarOnThenRefreshes()
    {
        var (model, core, _) = Make();
        model.RefreshNow();
        Assert.Equal(["set calendar.enabled=true", "calendar refresh"], core.Calls);
    }

    [Fact]
    public void AddingGoogleWhileOffTurnsTheCalendarOnThenStartsTheSignIn()
    {
        var (model, core, _) = Make();
        model.AddGoogle();
        Assert.Equal(["set calendar.enabled=true", "calendar add Google"], core.Calls);
    }

    [Fact]
    public void OpeningTheIcloudSheetWhileOffTurnsTheCalendarOn()
    {
        var (model, core, _) = Make();
        Assert.True(model.BeginIcloud());
        Assert.Equal(["set calendar.enabled=true"], core.Calls);
    }

    [Fact]
    public void ActionsWaitWhenTheCalendarCannotBeTurnedOn()
    {
        var (model, core, opened) = Make();
        core.FailNext = true;
        model.OpenWindow();
        core.FailNext = true;
        model.RefreshNow();
        core.FailNext = true;
        model.AddGoogle();
        core.FailNext = true;
        Assert.False(model.BeginIcloud());
        Assert.Empty(core.Calls);
        Assert.Empty(opened);
        Assert.NotNull(model.ErrorOf(CalendarPageModel.EnabledControl));
    }

    [Fact]
    public void ActionsWhileOnDoNotWriteTheSwitchAgain()
    {
        var (model, core, opened) = Make(enabled: true);
        model.OpenWindow();
        model.RefreshNow();
        Assert.Equal(["calendar refresh"], core.Calls);
        Assert.Equal(["window"], opened);
    }

    [Fact]
    public void IcloudNeedsAnAddressAndAPasswordAndSendsThemOnce()
    {
        var (model, core, _) = Make(enabled: true);
        Assert.NotNull(model.AddIcloud("not-an-address", "abcd-efgh"));
        Assert.NotNull(model.AddIcloud("me@icloud.com", ""));
        Assert.Empty(core.Calls);
        Assert.Null(model.AddIcloud("  me@icloud.com ", "abcd-efgh-ijkl-mnop"));
        Assert.Equal(["calendar add Icloud me@icloud.com secret"], core.Calls);
    }

    [Fact]
    public void ASignInPageOpensOnceAndOnlyOverHttps()
    {
        var (model, core, opened) = Make(enabled: true);
        core.CalendarAccountList.Add(Account(1, CalendarAccountState.Authorizing, "https://accounts.example.com/o/oauth2?state=1"));
        core.CalendarAccountList.Add(Account(2, CalendarAccountState.Authorizing, "http://accounts.example.com/plain"));
        core.CalendarAccountList.Add(Account(3, CalendarAccountState.Connected, "https://accounts.example.com/done"));
        model.Reload();
        model.Reload();
        Assert.Equal(["https://accounts.example.com/o/oauth2?state=1"], opened);
    }

    [Fact]
    public void TheUpNextWindowTakesOnlyTheCoresChoices()
    {
        var (model, core, _) = Make(enabled: true);
        model.SetUpcomingMinutes(7);
        Assert.Empty(core.Calls);
        model.SetUpcomingMinutes(15);
        Assert.Equal(["set calendar.upcoming_minutes=15"], core.Calls);
        Assert.Equal(15, model.UpcomingMinutes);
    }

    [Fact]
    public void HidingACalendarKeepsItTheDefault()
    {
        var (model, core, _) = Make(enabled: true);
        model.SetCalendarShown(new CalendarRecord(1, 9, CalendarFlags.Shown | CalendarFlags.Default | CalendarFlags.Writable, "Work", ""), shown: false);
        Assert.Equal(["calendar set 1/9 Default"], core.Calls);
    }

    [Fact]
    public void OnlyGoogleAndIcloudHaveNames()
    {
        Assert.Equal("Google Calendar", CalendarPageModel.ProviderName(CalendarProvider.Google));
        Assert.Equal("iCloud", CalendarPageModel.ProviderName(CalendarProvider.Icloud));
        Assert.Equal("Calendar", CalendarPageModel.ProviderName(CalendarProvider.Microsoft));
    }
}
