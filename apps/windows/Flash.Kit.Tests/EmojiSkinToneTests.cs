using System.Collections.Concurrent;
using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The emoji skin tone: its Settings choices, and the real core toning the grid's rows after a change.</summary>
public sealed class EmojiSkinToneTests
{
    private static readonly TimeSpan _wait = TimeSpan.FromSeconds(5);

    [Fact]
    public void TheChoicesAreTheCoresSixTonesWithTheirWavingHand()
    {
        Assert.Equal(["default", "light", "medium_light", "medium", "medium_dark", "dark"], EmojiGrid.SkinTones.Select(t => t.Value));
        Assert.Equal(["Default", "Light", "Medium Light", "Medium", "Medium Dark", "Dark"], EmojiGrid.SkinTones.Select(t => t.Title));
        Assert.Equal("\U0001F44B", EmojiGrid.SkinTones[0].Sample);
        Assert.Equal("\U0001F44B\U0001F3FE", EmojiGrid.SkinTones[4].Sample);
    }

    [Theory]
    [InlineData("medium_dark", "medium_dark")]
    [InlineData("", "default")]
    [InlineData(null, "default")]
    [InlineData("purple", "default")]
    public void AnUnknownToneReadsAsTheDefault(string? stored, string shown) =>
        Assert.Equal(shown, EmojiGrid.SkinToneOf(stored));

    [Fact]
    public void AHandEditedToneShowsAndAnUnknownOneReadsAsDefault()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();
        Assert.Equal("default", general.EmojiSkinTone);
        core.Values["emoji.skin_tone"] = "\"dark\"";
        general.Reload();
        Assert.Equal("dark", general.EmojiSkinTone);
        core.Values.Remove("emoji.skin_tone");
        general.Reload();
        Assert.Equal("default", general.EmojiSkinTone);
    }

    [Fact]
    public void ARefusedToneShowsUnderTheControl()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();
        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "emoji.skin_tone must be a known tone", "");
        general.SetEmojiSkinTone("purple");
        Assert.Equal("emoji.skin_tone must be a known tone", general.ErrorOf(GeneralPageModel.SkinToneControl));
        Assert.Equal("default", general.EmojiSkinTone);
    }

    // The real core: the tone the General page writes reaches the emoji grid. The shown results go stale,
    // the session runs its query again, and the grid's block arrives toned.
    [Fact]
    public void TheToneSetInSettingsTonesTheGridsNextBlock()
    {
        using var scratch = new Scratch("emoji-tone");
        using var events = new BlockingCollection<FlashEvent>();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = events.Add, Features2 = CoreFeatures2.Emoji });
        var client = new CoreClient(core);
        var session = new SearchSession(client, new FakeTimers(), _ => { });
        try
        {
            session.EnterScope(SearchScope.Emoji, "waving hand");
            Assert.Equal("\U0001F44B", FirstTitle(session, events, _ => true));

            var general = new GeneralPageModel(client, new SettingsServices());
            general.Reload();
            general.SetEmojiSkinTone("medium_dark");
            Assert.Null(general.ErrorOf(GeneralPageModel.SkinToneControl));
            Assert.Equal("medium_dark", general.EmojiSkinTone);
            Assert.Equal("\"medium_dark\"", client.GetSetting("emoji.skin_tone"));

            Assert.Equal("\U0001F44B\U0001F3FE", FirstTitle(session, events, e => e is ResultsStaleEvent));
        }
        finally
        {
            session.Clear();
            while (events.TryTake(out var left))
            {
                (left as ResultsEvent)?.Block.Dispose();
            }
        }
    }

    // Feeds the core's events to the session as the app's event pump does, and returns the first title of
    // the block the session holds once <paramref name="until"/> was seen and a newer block arrived.
    private static string FirstTitle(SearchSession session, BlockingCollection<FlashEvent> events, Func<FlashEvent, bool> until)
    {
        var deadline = DateTime.UtcNow + _wait;
        var seen = false;
        var before = session.Block?.QueryNo;
        while (events.TryTake(out var e, Math.Max(0, (int)(deadline - DateTime.UtcNow).TotalMilliseconds)))
        {
            if (!seen && until(e))
            {
                seen = true;
                if (e is ResultsStaleEvent)
                {
                    session.ResultsStale(visible: true);
                    continue;
                }
            }
            if (e is ResultsEvent r)
            {
                session.OnResults(new CoreRowBlock(r.Block));
                if (seen && session.Block is { Count: > 0 } block && block.QueryNo != before)
                {
                    return block.Record(0).Title;
                }
            }
        }
        throw new TimeoutException("no toned block");
    }
}
