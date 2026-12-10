using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Core;

namespace Flash.Bridge.Tests;

public sealed class WebPanelTests
{
    [Fact]
    public void LayoutsAndNumbersMatchNative()
    {
        Assert.Equal(24, Marshal.SizeOf<FlashWebCheck>());
        Assert.Equal(40, Marshal.SizeOf<FlashWebVisit>());
        Assert.Equal(88, Marshal.SizeOf<FlashQuicklinkInput>());
        Assert.Equal((ulong)CoreFeatures.WebPanel, NativeMethods.FLASH_CONFIG_FLAG_WEB_PANEL);
        Assert.Equal(59u, (uint)Flash.Core.FlashActionKind.OpenWebPanel);
        Assert.Equal(37u, (uint)SearchScope.WebHistory);
        Assert.Equal(59u, (uint)RowActionKind.WebBack);
        Assert.Equal(63u, (uint)RowActionKind.DeleteWebPage);
    }

    [Fact]
    public void WebCheckActionsHistoryAndQuicklinkRoundTrip()
    {
        using var dir = new Scratch("web-panel");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.WebPanel });

        var https = core.WebCheck("https://developer.mozilla.org/en-US/docs");
        Assert.Equal(WebTarget.Panel, https.Target);
        Assert.Equal(WebCheckFlags.None, https.Flags);
        Assert.Equal("developer.mozilla.org", https.Host);
        Assert.Equal(120_000u, https.KeepMs);

        var local = core.WebCheck("http://127.0.0.1:8080/test");
        Assert.Equal(WebTarget.Panel, local.Target);
        Assert.True(local.Flags.HasFlag(WebCheckFlags.NotSecure));
        Assert.Equal("127.0.0.1", local.Host);

        var mail = core.WebCheck("mailto:user@example.com");
        Assert.Equal(WebTarget.Os, mail.Target);
        Assert.Equal(0u, mail.KeepMs);

        var refused = core.WebCheck("javascript:alert(1)");
        Assert.Equal(WebTarget.Refused, refused.Target);

        var actions = core.WebActions(WebState.CanGoBack | WebState.CanGoForward);
        Assert.Equal(6, actions.Count);
        Assert.Equal(RowActionKind.OpenInBrowser, actions[0].Kind);
        Assert.Equal("Open in Browser", actions[0].Footer);
        Assert.Equal(RowActionKind.WebBack, actions[1].Kind);

        core.WebVisit("https://example.com/a", "Example A");
        core.WebVisit("https://example.com/a", "Example A2", WebVisitFlags.TitleOnly);
        core.Flush(TimeSpan.FromSeconds(5));

        Assert.Equal(1ul, core.WebHistoryClear());
        Assert.Throws<FlashException>(() => core.WebHistoryDelete(999));

        var qlId = core.PutQuicklink(new QuicklinkInput(
            0,
            "MDN",
            "https://developer.mozilla.org/?q={query}",
            OpensInFlash: true));
        var saved = core.Quicklinks().Single(q => q.Id == qlId);
        Assert.True(saved.OpensInFlash);
    }
}
