using System.Text.RegularExpressions;
using Flash.Kit.WebPanel;

namespace Flash.Kit.Tests;

public sealed class WebPanelKeysTests
{
    private const string Secret = "0123456789ABCDEF0123456789ABCDEF";

    private static string Message(string word) => $"\"flash-key:{Secret}:{word}\"";

    [Theory]
    [InlineData("escape", WebPageKey.Escape)]
    [InlineData("open-in-browser", WebPageKey.OpenInBrowser)]
    [InlineData("actions", WebPageKey.Actions)]
    [InlineData("address", WebPageKey.Address)]
    [InlineData("reload", WebPageKey.Reload)]
    [InlineData("back", WebPageKey.Back)]
    [InlineData("forward", WebPageKey.Forward)]
    [InlineData("zoom-in", WebPageKey.ZoomIn)]
    [InlineData("zoom-out", WebPageKey.ZoomOut)]
    [InlineData("zoom-reset", WebPageKey.ZoomReset)]
    [InlineData("copy-url", WebPageKey.CopyUrl)]
    [InlineData("settings", WebPageKey.Settings)]
    public void TheScriptsMessagesNameTheirKeys(string word, WebPageKey expected)
    {
        Assert.Equal(expected, WebPanelKeys.Parse(Message(word), Secret));
        Assert.Equal(Message(word), WebPanelKeys.MessageJson(Secret, word));
    }

    // Any page can post anything; only the exact words the script posts, with the host's secret, count.
    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("\"flash-key:escape\"")]
    [InlineData("\"flash-key:00000000000000000000000000000000:escape\"")]
    [InlineData("\"flash-key:0123456789abcdef0123456789abcdef:escape\"")]
    [InlineData("flash-key:0123456789ABCDEF0123456789ABCDEF:escape")]
    [InlineData("\"flash-key:0123456789ABCDEF0123456789ABCDEF:Escape\"")]
    [InlineData("\"flash-key:0123456789ABCDEF0123456789ABCDEF:escape \"")]
    [InlineData("\"flash-key:0123456789ABCDEF0123456789ABCDEF:quit\"")]
    [InlineData("{\"key\":\"flash-key:0123456789ABCDEF0123456789ABCDEF:escape\"}")]
    [InlineData("[\"flash-key:0123456789ABCDEF0123456789ABCDEF:escape\"]")]
    [InlineData("\"flash-key:0123456789ABCDEF0123456789ABCDEF:\\u0065scape\"")]
    [InlineData("42")]
    public void AnythingElseAPagePostsIsIgnored(string? json) => Assert.Null(WebPanelKeys.Parse(json, Secret));

    // Every quoted word of two letters or more the script returns is one the parser knows, and every key has one;
    // the single letters are the keys it matches, and capitalised words are the page's own key names.
    [Fact]
    public void TheScriptPostsOnlyTheWordsTheParserKnows()
    {
        var script = WebPanelKeys.ScriptFor(Secret);
        var posted = Regex.Matches(script, "'([a-z]+(?:-[a-z]+)*)'")
            .Select(m => m.Groups[1].Value)
            .Where(w => w.Length > 1 && w != "keydown")
            .ToHashSet(StringComparer.Ordinal);
        Assert.Equal(WebPanelKeys.Words.ToHashSet(StringComparer.Ordinal), posted);
        Assert.Equal(Enum.GetValues<WebPageKey>().Length, WebPanelKeys.Words.Count());
        foreach (var word in posted)
        {
            Assert.NotNull(WebPanelKeys.Parse(Message(word), Secret));
        }
        Assert.Contains("window !== window.top", script, StringComparison.Ordinal);
        Assert.Contains("e.isComposing", script, StringComparison.Ordinal);
        Assert.Contains("if (!e.isTrusted) { return; }", script, StringComparison.Ordinal);
        Assert.Contains("post('flash-key:" + Secret + ":' + name)", script, StringComparison.Ordinal);
    }

    [Fact]
    public void EveryKeyHasItsOwnWord() =>
        Assert.Equal(
            Enum.GetValues<WebPageKey>().ToHashSet(),
            WebPanelKeys.Words.Select(w => WebPanelKeys.Parse(Message(w), Secret)!.Value).ToHashSet());

    // Each web view gets its own secret, so one page cannot learn another's, and the secret needs no escaping.
    [Fact]
    public void EachSecretIsFreshAndPlainHex()
    {
        var first = WebPanelKeys.NewSecret();
        var second = WebPanelKeys.NewSecret();
        Assert.NotEqual(first, second);
        Assert.Matches("^[0-9A-F]{32}$", first);
        Assert.Null(WebPanelKeys.Parse(WebPanelKeys.MessageJson(first, "escape"), second));
    }

    // Enter, the arrows, Backspace and typing would act on the rows under the page; only Settings gets through.
    [Theory]
    [InlineData(0xBC, true, true)]
    [InlineData(0xBC, false, false)]
    [InlineData(0x0D, false, false)]
    [InlineData(0x0D, true, false)]
    [InlineData(0x26, false, false)]
    [InlineData(0x28, false, false)]
    [InlineData(0x08, false, false)]
    [InlineData(0x25, false, false)]
    [InlineData(0x27, false, false)]
    [InlineData(0x41, false, false)]
    public void OnlySettingsLeavesTheSearchFieldForTheLauncher(int virtualKey, bool isControlDown, bool expected) =>
        Assert.Equal(expected, WebPanelKeys.ReachesLauncher(virtualKey, isControlDown));
}
