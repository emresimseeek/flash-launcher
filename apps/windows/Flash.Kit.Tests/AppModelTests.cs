using Flash.Kit.App;
using Flash.Kit.Apps;

namespace Flash.Kit.Tests;

public sealed class AppModelTests
{
    [Fact]
    public void ErrorStatesHaveTheirTexts()
    {
        Assert.Equal(new StatusLine("Flash could not start: boom", StatusTone.Danger), new AppModel { StartError = "Flash could not start: boom" }.Current);
        Assert.Equal(StatusTone.Danger, new AppModel { HotkeyError = "Alt+Space is used by another app. Choose another shortcut." }.Current!.Tone);
        Assert.Equal(new StatusLine("That app could not be opened", StatusTone.Secondary), new AppModel { Open = OpenStatus.CouldNotOpen }.Current);
        Assert.Equal(new StatusLine("That app is no longer there", StatusTone.Secondary), new AppModel { Open = OpenStatus.Gone }.Current);
        Assert.Equal(new StatusLine("Flash had a problem: disk", StatusTone.Danger), new AppModel { BackgroundError = "disk" }.Current);
        Assert.Equal(new StatusLine("Flash could not read the app list", StatusTone.Secondary), new AppModel { Catalog = CatalogStatus.NotRead }.Current);
        Assert.Equal(new StatusLine("No apps were found", StatusTone.Secondary), new AppModel { Catalog = CatalogStatus.NoApps }.Current);
        Assert.Equal(new StatusLine("No results", StatusTone.Secondary), AppModel.NoResults);
        Assert.Null(new AppModel().Current);
    }

    [Fact]
    public void StatusLineShowsTheMostSeriousFirst()
    {
        var model = new AppModel
        {
            StartError = "start",
            HotkeyError = "hotkey",
            Open = OpenStatus.CouldNotOpen,
            BackgroundError = "background",
            Catalog = CatalogStatus.NotRead,
        };
        Assert.Equal("start", model.Current!.Text);
        model.StartError = null;
        Assert.Equal("hotkey", model.Current!.Text);
        model.HotkeyError = null;
        Assert.Equal("That app could not be opened", model.Current!.Text);
        model.Open = null;
        Assert.Equal("Flash had a problem: background", model.Current!.Text);
        model.BackgroundError = null;
        Assert.Equal("Flash could not read the app list", model.Current!.Text);
    }
}
