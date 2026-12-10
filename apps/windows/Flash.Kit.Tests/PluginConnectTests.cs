using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

public sealed class PluginConnectTests
{
    // Never a real account: every grant, sign-in and token write stays in this fake.
    private sealed class FakeConnectCore : IPluginConnectCore
    {
        public OAuthGrantRecord Grant { get; set; } = new();

        public FlashException? Fail { get; set; }

        public List<string> Calls { get; } = [];

        public void SignInPlugin(string plugin)
        {
            Calls.Add($"sign-in {plugin}");
            if (Fail is { } fail)
            {
                throw fail;
            }
        }

        public OAuthGrantRecord PluginOAuth(string plugin)
        {
            Calls.Add($"grant {plugin}");
            return Grant;
        }

        public void SetPluginSetting(string plugin, string key, string value)
        {
            Calls.Add($"set {plugin} {key} {value}");
            if (Fail is { } fail)
            {
                throw fail;
            }
        }
    }

    private readonly FakeConnectCore _core = new();
    private readonly List<Uri> _opened = [];

    private PluginConnectModel Model(string scope = "flash/notion#search")
    {
        var model = new PluginConnectModel(_core, _opened.Add);
        model.Enter(scope);
        return model;
    }

    [Theory]
    [InlineData(1, "Sign in to Notion", true)]
    [InlineData(2, "Sign in to Notion", false)]
    [InlineData(1, "Sign in to Linear", false)]
    [InlineData(0, "", false)]
    public void OnlyTheLoneSignInRowAsksForTheSurface(int rows, string title, bool expected) =>
        Assert.Equal(expected, PluginConnectModel.Wants(rows, title));

    [Theory]
    [InlineData("flash/notion#search", "flash/notion")]
    [InlineData("flash/notion", "flash/notion")]
    [InlineData("a#b#c", "a")]
    public void TheBaseIdDropsTheCommand(string scope, string expected) =>
        Assert.Equal(expected, PluginConnectModel.BasePluginId(scope));

    [Fact]
    public void SignInOpensTheGrantsBrowserPageOnly()
    {
        _core.Grant = new OAuthGrantRecord(State: OAuthState.InBrowser, OpenUrl: "https://example.test/authorize");
        var model = Model();
        Assert.Equal(ConnectFollowUp.None, model.SignIn());
        Assert.Equal(["sign-in flash/notion", "grant flash/notion"], _core.Calls);
        Assert.Equal([new Uri("https://example.test/authorize")], _opened);
        Assert.Equal("Finish sign-in in your browser \u2014 Flash updates automatically.", model.Status);
    }

    [Fact]
    public void TheGrantPageOpensOnceUntilTheUserAsksAgain()
    {
        _core.Grant = new OAuthGrantRecord(State: OAuthState.InBrowser, OpenUrl: "https://example.test/authorize");
        var model = Model();
        _ = model.SignIn();
        _ = model.HandleOAuthChanged("flash/notion");
        _ = model.HandleOAuthChanged("flash/notion#search");
        Assert.Single(_opened);
        Assert.Equal("Finish sign-in in your browser \u2014 Flash updates automatically.", model.Status);
        _ = model.SignIn();
        Assert.Equal(2, _opened.Count);
        _core.Grant = new OAuthGrantRecord(State: OAuthState.CodeShown, OpenUrl: "https://example.test/device");
        _ = model.HandleOAuthChanged("flash/notion");
        Assert.Equal(3, _opened.Count);
    }

    [Fact]
    public void OnlyAStoredTokenEmptiesTheField()
    {
        var model = Model();
        Assert.True(PluginConnectModel.IsSaved(model.SaveToken("ntn_fake")));
        _core.Fail = new FlashException(FlashErrorKind.NotFound, "store refused", "");
        Assert.False(PluginConnectModel.IsSaved(model.SaveToken("ntn_fake")));
        Assert.False(PluginConnectModel.IsSaved(model.SaveToken("  ")));
    }

    [Fact]
    public void AGrantUrlThatIsNotAWebPageIsNeverOpened()
    {
        _core.Grant = new OAuthGrantRecord(State: OAuthState.InBrowser, OpenUrl: "file:///C:/Windows/notepad.exe");
        var model = Model();
        _ = model.SignIn();
        Assert.Empty(_opened);
        Assert.Equal("Opening browser to sign in\u2026", model.Status);
    }

    [Fact]
    public void ASignInTheCoreRefusesShowsItsMessage()
    {
        _core.Fail = new FlashException(FlashErrorKind.NotFound, "fake refusal", "");
        var model = Model();
        Assert.Equal(ConnectFollowUp.None, model.SignIn());
        Assert.Equal("fake refusal", model.Status);
        Assert.Empty(_opened);
    }

    public static TheoryData<OAuthState, OAuthReason, string?, ConnectFollowUp> Outcomes => new()
    {
        { OAuthState.SignedIn, OAuthReason.None, "Signed in \u2014 loading workspace\u2026", ConnectFollowUp.Research },
        { OAuthState.SignedOut, OAuthReason.ClientIdMissing, "OAuth isn't configured on this build \u2014 press Tab to paste an integration token below.", ConnectFollowUp.FocusToken },
        { OAuthState.SignedOut, OAuthReason.Unavailable, "OAuth isn't configured on this build \u2014 press Tab to paste an integration token below.", ConnectFollowUp.FocusToken },
        { OAuthState.SignedOut, OAuthReason.Offline, "No internet connection. Try again when online.", ConnectFollowUp.None },
        { OAuthState.SignedOut, OAuthReason.Declined, "Sign-in cancelled. Press Enter to try again.", ConnectFollowUp.None },
        { OAuthState.SignedOut, OAuthReason.TimedOut, "Sign-in timed out. Press Enter to try again.", ConnectFollowUp.None },
        { OAuthState.SignedOut, OAuthReason.CodeExpired, "Sign-in timed out. Press Enter to try again.", ConnectFollowUp.None },
        { OAuthState.Starting, OAuthReason.None, "Connecting\u2026", ConnectFollowUp.None },
        { OAuthState.Finishing, OAuthReason.None, "Connecting\u2026", ConnectFollowUp.None },
        { OAuthState.SignedOut, OAuthReason.None, null, ConnectFollowUp.None },
        { OAuthState.SignedOut, OAuthReason.Provider, "Sign-in failed \u2014 press Tab to paste an integration token or open Settings.", ConnectFollowUp.FocusToken },
    };

    [Theory]
    [MemberData(nameof(Outcomes))]
    public void GrantChangesBecomeTheMacsLines(OAuthState state, OAuthReason reason, string? line, ConnectFollowUp follow)
    {
        _core.Grant = new OAuthGrantRecord(State: state, Reason: reason);
        var model = Model();
        Assert.Equal(follow, model.HandleOAuthChanged("flash/notion"));
        Assert.Equal(line, model.Status);
    }

    [Fact]
    public void AnotherPluginsChangeOrAClosedSurfaceIsIgnored()
    {
        _core.Grant = new OAuthGrantRecord(State: OAuthState.SignedIn);
        var model = Model();
        Assert.Equal(ConnectFollowUp.None, model.HandleOAuthChanged("flash/linear"));
        model.Leave();
        Assert.Equal(ConnectFollowUp.None, model.HandleOAuthChanged("flash/notion"));
        Assert.Empty(_core.Calls);
        Assert.Null(model.Status);
    }

    [Fact]
    public void APastedTokenIsSavedTrimmedAndTheScopeSearchedAgain()
    {
        var model = Model();
        Assert.Equal(ConnectFollowUp.None, model.SaveToken("   "));
        Assert.Equal(ConnectFollowUp.Research, model.SaveToken("  ntn_fake  "));
        Assert.Equal(["set flash/notion token ntn_fake"], _core.Calls);
        Assert.Equal("Connected \u2014 loading workspace\u2026", model.Status);
        _core.Fail = new FlashException(FlashErrorKind.NotFound, "store refused", "");
        Assert.Equal(ConnectFollowUp.None, model.SaveToken("ntn_fake"));
        Assert.Equal("store refused", model.Status);
    }

    [Fact]
    public void ReenteringTheSameScopeKeepsItsLine()
    {
        _core.Grant = new OAuthGrantRecord(Reason: OAuthReason.Offline);
        var model = Model();
        _ = model.HandleOAuthChanged("flash/notion");
        model.Enter("flash/notion#search");
        Assert.NotNull(model.Status);
        model.Enter("flash/other");
        Assert.Null(model.Status);
    }
}
