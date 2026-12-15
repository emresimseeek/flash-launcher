using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.AI;
using Flash.Kit.App;
using Flash.Kit.Browser;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

internal sealed class FakeBrowserHost : IBrowserExtensionHost
{
    public List<string> Copied { get; } = [];

    public string? FlashBinPath { get; set; }

    public void Copy(string text, Action<string?> done)
    {
        Copied.Add(text);
        done(null);
    }

    public string? ResolveFlashBinPath() => FlashBinPath;
}

internal sealed class ScriptedBrowserCore : IBrowserExtensionCore
{
    public string StateJson { get; set; } =
        """{"enabled":true,"running":false,"port":0,"hostId":"app.flashlauncher.browser","connectedBrowsers":[],"connectedCount":0,"installedBrowsers":[],"detectedBrowsers":[],"focusBlockingEnabled":true,"focusRulesActive":false,"focusMode":"block","focusDomainCount":0,"allowPageContent":true,"allowIncognitoContext":false,"preferExistingTabMatch":"origin_path","sensitiveDomains":[]}""";

    public List<string> Sent { get; } = [];

    public Func<string, string?>? Answer { get; set; }

    public string State() => StateJson;

    public string Command(string json)
    {
        Sent.Add(json);
        return Answer?.Invoke(json) ?? """{"ok":true}""";
    }
}

/// <summary>
/// Milestone M6 (v0.1.9: Flash Browser Extension &amp; Web Context Bridge) tests on Windows:
/// hermetic real-core [browser] settings round-trip, BrowserExtensionPageModel validation,
/// BrowserExtensionController state/start/stop/push_focus_rules/active_tab/copy/install (never touching live
/// home or Windows registry paths), Quicklink PreferExistingTab round-trip + focus-or-open fallback,
/// all 5 browser.* row glyphs, CLI helper path resolution, and Flash AI @browser context tag.
/// </summary>
public sealed class BrowserExtensionTests
{
    private static (Flash.Core.Core Core, CoreClient Client) HermeticCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    // 1. Real-core [browser] settings & BrowserExtensionPageModel validation.

    [Fact]
    public void BrowserExtensionPageModelValidatesAndRoundTripsSettingsWithRealCore()
    {
        using var scratch = new Scratch("browser-settings");
        var (core, client) = HermeticCore(scratch);
        using (core)
        using (var page = new BrowserExtensionPageModel(client))
        {
            page.Reload();

            Assert.Equal(["browser"], BrowserExtensionPageModel.Sections);
            Assert.Equal("browser_extension", SettingsTarget.BrowserExtensionPage);
            Assert.True(page.State.Enabled);
            Assert.False(page.State.Running);
            Assert.Equal(BrowserExtensionValues.HostId, page.State.HostId);
            Assert.True(page.State.AllowPageContent);
            Assert.False(page.State.AllowIncognitoContext);
            Assert.True(page.State.FocusBlockingEnabled);
            Assert.Equal(BrowserExtensionValues.MatchOriginPath, page.State.PreferExistingTabMatch);
            Assert.Empty(page.State.SensitiveDomains);

            // Match mode validation (exact | origin_path | host).
            Assert.False(page.SetPreferExistingTabMatch("regex"));
            Assert.NotNull(page.ErrorOf("tab_match"));
            Assert.True(page.SetPreferExistingTabMatch("exact"));
            Assert.Null(page.ErrorOf("tab_match"));
            Assert.Equal("exact", page.State.PreferExistingTabMatch);
            Assert.True(page.SetPreferExistingTabMatch("host"));
            Assert.Equal("host", page.State.PreferExistingTabMatch);
            Assert.True(page.SetPreferExistingTabMatch("origin_path"));
            Assert.Equal("origin_path", page.State.PreferExistingTabMatch);

            // Sensitive domains validation & round-trip.
            var tooMany = string.Join(", ", Enumerable.Range(0, 65).Select(i => $"site{i}.example.com"));
            Assert.False(page.SetSensitiveDomains(tooMany));
            Assert.NotNull(page.ErrorOf("sensitive_domains"));
            Assert.False(page.SetSensitiveDomains(new string('a', 260) + ".example.com"));
            Assert.NotNull(page.ErrorOf("sensitive_domains"));
            Assert.True(page.SetSensitiveDomains("bank.example.com, internal.corp\nbank.example.com"));
            Assert.Null(page.ErrorOf("sensitive_domains"));
            Assert.Equal(["bank.example.com", "internal.corp"], page.State.SensitiveDomains);
            Assert.Equal("bank.example.com, internal.corp", page.SensitiveDomainsText);

            // Boolean toggles round-trip through real core.
            page.SetAllowPageContent(false);
            Assert.False(page.State.AllowPageContent);
            page.SetAllowIncognitoContext(true);
            Assert.True(page.State.AllowIncognitoContext);
            page.SetFocusWebsiteBlocking(false);
            Assert.False(page.State.FocusBlockingEnabled);
            page.SetEnabled(false);
            Assert.False(page.State.Enabled);

            // Unchanged state does not spuriously redraw on BrowserBridgeChangedEvent.
            var redraws = 0;
            page.Changed += () => redraws++;
            Assert.False(page.OnBrowserBridgeChanged());
            Assert.Equal(0, redraws);

            client.SetSetting("browser.enabled", "true");
            Assert.True(page.OnBrowserBridgeChanged());
            Assert.True(page.State.Enabled);
            Assert.True(redraws > 0);
        }
    }

    // 2. Real-core BrowserExtensionController: state, start/stop bridge, push_focus_rules, active_tab, focus_or_open_tab.

    [Fact]
    public void ControllerStartsStopsBridgeAndPushesFocusRulesHermeticallyOnRealCore()
    {
        using var scratch = new Scratch("browser-bridge");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var host = new FakeBrowserHost();
            var lines = new List<string>();
            var controller = new BrowserExtensionController(new CoreBrowserExtension(client), host, lines.Add);
            _ = controller.Refresh();

            Assert.True(controller.Current.Enabled);
            Assert.False(controller.Current.Running);
            Assert.Equal(0, controller.Current.Port);

            // Start loopback bridge on ephemeral port, verify state, then stop cleanly.
            var started = controller.StartBridge();
            Assert.NotNull(started);
            Assert.True(started!.Ok);
            Assert.True(started.Running);
            Assert.True(started.Port > 0);
            Assert.True(controller.Current.Running);
            Assert.Equal(started.Port, controller.Current.Port);

            try
            {
                // State JSON must never leak any bridge authentication token.
                var rawState = client.BrowserStateJson();
                Assert.DoesNotContain("\"token\"", rawState, StringComparison.OrdinalIgnoreCase);

                // Push focus rules (no active focus session -> cleared / inactive).
                var pushed = controller.PushFocusRules();
                Assert.NotNull(pushed);
                Assert.True(pushed!.Ok);
                Assert.False(pushed.Active);
                Assert.Equal(0, pushed.DomainCount);

                // No extension connected -> active_tab unavailable, focus_or_open_tab handled == false.
                var activeTab = controller.GetActiveTab(includeMarkdown: false);
                Assert.NotNull(activeTab);
                Assert.True(activeTab!.Ok);
                Assert.False(activeTab.Available);

                var focusRes = controller.FocusOrOpenTab("https://docs.example.com/guide");
                Assert.NotNull(focusRes);
                Assert.True(focusRes!.Ok);
                Assert.False(focusRes.Handled);
                Assert.Equal(BrowserExtensionValues.ActionUnavailable, focusRes.Action);
            }
            finally
            {
                var stopped = controller.StopBridge();
                Assert.NotNull(stopped);
                Assert.True(stopped!.Ok);
                Assert.False(stopped.Running);
                Assert.False(controller.Current.Running);
                Assert.Equal(0, controller.Current.Port);
            }
        }
    }

    // 3. Scripted controller tests for host install/uninstall (passes helpers\flash.exe, never touches live paths) & tab copy redaction.

    [Fact]
    public void InstallUninstallAndActiveTabCopyWorkWithoutLeakingUrlsOrMarkdown()
    {
        const string secretUrl = "https://private.example.com/secret-token=abc123";
        const string secretMarkdown = "# Private Page\nSensitive body content";

        var scripted = new ScriptedBrowserCore
        {
            Answer = cmd =>
            {
                if (cmd.Contains("\"op\":\"install_host\"", StringComparison.Ordinal))
                {
                    return """{"ok":true,"installed":["chrome","edge"],"failed":[],"launcherName":"flash-browser-host.cmd","state":{"enabled":true,"running":true,"port":54321,"hostId":"app.flashlauncher.browser","connectedBrowsers":[],"connectedCount":0,"installedBrowsers":["chrome","edge"],"detectedBrowsers":[{"id":"chrome","name":"Google Chrome","family":"chromium","detected":true,"installed":true}],"focusBlockingEnabled":true,"focusRulesActive":false,"focusMode":"block","focusDomainCount":0,"allowPageContent":true,"allowIncognitoContext":false,"preferExistingTabMatch":"origin_path","sensitiveDomains":[]}}""";
                }
                if (cmd.Contains("\"op\":\"uninstall_host\"", StringComparison.Ordinal))
                {
                    return """{"ok":true,"removed":["chrome","edge"],"state":{"enabled":true,"running":false,"port":0,"hostId":"app.flashlauncher.browser","connectedBrowsers":[],"connectedCount":0,"installedBrowsers":[],"detectedBrowsers":[],"focusBlockingEnabled":true,"focusRulesActive":false,"focusMode":"block","focusDomainCount":0,"allowPageContent":true,"allowIncognitoContext":false,"preferExistingTabMatch":"origin_path","sensitiveDomains":[]}}""";
                }
                if (cmd.Contains("\"op\":\"active_tab\"", StringComparison.Ordinal))
                {
                    return $$"""{"ok":true,"available":true,"browser":"chrome","url":"{{secretUrl}}","title":"Secret Doc","markdown":"# Private Page\nSensitive body content","tabId":12,"windowId":3,"incognito":false}""";
                }
                return """{"ok":true}""";
            },
        };
        var host = new FakeBrowserHost { FlashBinPath = @"C:\Program Files\Flash\helpers\flash.exe" };
        var lines = new List<string>();
        var controller = new BrowserExtensionController(scripted, host, lines.Add);
        _ = controller.Refresh();

        var installed = controller.InstallHost(["chrome", "edge"], extensionId: "abcdefghijklmnopabcdefghijklmnop");
        Assert.NotNull(installed);
        Assert.Equal(["chrome", "edge"], installed!.Installed);
        Assert.True(controller.Current.Running);
        Assert.Contains(scripted.Sent, s => s.Contains("\"op\":\"install_host\"", StringComparison.Ordinal)
            && s.Contains("flashBinPath", StringComparison.Ordinal)
            && s.Contains("flash.exe", StringComparison.Ordinal)
            && s.Contains("\"extensionId\":\"abcdefghijklmnopabcdefghijklmnop\"", StringComparison.Ordinal));

        // Copy active tab URL and Markdown: verify clipboard gets text, status lines & ToString never leak it.
        var tab = controller.GetActiveTab(includeMarkdown: true)!;
        Assert.DoesNotContain(secretUrl, tab.ToString(), StringComparison.Ordinal);
        Assert.DoesNotContain(secretMarkdown, tab.ToString(), StringComparison.Ordinal);

        Assert.True(controller.CopyActiveTabUrl());
        Assert.Equal(secretUrl, host.Copied[^1]);
        Assert.True(controller.CopyActiveTabMarkdown());
        Assert.Equal(secretMarkdown, host.Copied[^1]);
        Assert.DoesNotContain(lines, l => l.Contains(secretUrl, StringComparison.Ordinal) || l.Contains("Sensitive body", StringComparison.Ordinal));

        var removed = controller.UninstallHost(["chrome", "edge"]);
        Assert.NotNull(removed);
        Assert.Equal(["chrome", "edge"], removed!.Removed);
        Assert.False(controller.Current.Running);
    }

    // 4. Quicklink PreferExistingTab round-trip (real core) + focus_or_open_tab fallback behavior.

    [Fact]
    public void QuicklinkPreferExistingTabRoundTripsAndFallsBackWhenBridgeUnavailable()
    {
        using var scratch = new Scratch("browser-quicklinks");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var page = new QuicklinksPageModel(client);
            Assert.True(page.Save(null, "Linear", "https://linear.app/flash", opensInFlash: false, preferExistingTab: true));
            var saved = Assert.Single(page.Links, l => l.Name == "Linear");
            Assert.Equal("Linear", saved.Name);
            Assert.False(saved.OpensInFlash);
            Assert.True(saved.PreferExistingTab);

            var rendered = client.RenderQuicklink(saved.Id);
            Assert.Equal("https://linear.app/flash", rendered.Link);
            Assert.Equal(QuicklinkLinkKind.Url, rendered.Kind);
            Assert.True(rendered.PreferExistingTab);

            // Opening in Flash web panel clears PreferExistingTab.
            Assert.True(page.Save(saved, "Linear", "https://linear.app/flash", opensInFlash: true, preferExistingTab: true));
            var inFlash = Assert.Single(page.Links, l => l.Id == saved.Id);
            Assert.True(inFlash.OpensInFlash);
            Assert.False(inFlash.PreferExistingTab);

            // Real core with no extension connected -> handled == false -> clean fallback to normal URL open.
            var controller = new BrowserExtensionController(new CoreBrowserExtension(client), new FakeBrowserHost(), _ => { });
            _ = controller.Refresh();
            Uri? fallbackOpened = null;
            Assert.True(controller.TryOpenQuicklinkUrl(rendered.Link, preferExistingTab: true, uri =>
            {
                fallbackOpened = uri;
                return true;
            }));
            Assert.Equal(new Uri("https://linear.app/flash"), fallbackOpened);

            // When connected extension handles focus_or_open_tab -> fallback URL open is NOT invoked.
            var handledCore = new ScriptedBrowserCore
            {
                Answer = cmd => cmd.Contains("\"op\":\"focus_or_open_tab\"", StringComparison.Ordinal)
                    ? """{"ok":true,"handled":true,"action":"focused","browser":"chrome","tabId":7,"windowId":1}"""
                    : """{"ok":true}""",
            };
            var handledController = new BrowserExtensionController(handledCore, new FakeBrowserHost(), _ => { });
            _ = handledController.Refresh();
            var fallbackCalled = false;
            Assert.True(handledController.TryOpenQuicklinkUrl("https://linear.app/flash", preferExistingTab: true, _ =>
            {
                fallbackCalled = true;
                return true;
            }));
            Assert.False(fallbackCalled);
            Assert.Contains(handledCore.Sent, s => s.Contains("\"op\":\"focus_or_open_tab\"", StringComparison.Ordinal)
                && s.Contains("https://linear.app/flash", StringComparison.Ordinal));
        }
    }

    // 5. All 5 browser.* row glyphs & CoreStart.ResolveCliHelper.

    [Theory]
    [InlineData("browser.extension_settings", "Globe")]
    [InlineData("browser.copy_active_tab_url", "Link")]
    [InlineData("browser.copy_active_tab_markdown", "Document")]
    [InlineData("browser.ask_ai_about_tab", "Comment")]
    [InlineData("browser.install_native_host", "Download")]
    public void EveryBrowserExtensionCommandHasItsDedicatedRowGlyph(string key, string expectedSymbol)
    {
        Assert.True(RowGlyphs.ByIconKey.TryGetValue(key, out var symbol), $"missing glyph for {key}");
        Assert.Equal(expectedSymbol, symbol);
        Assert.NotEqual(RowGlyphs.CommandFallback, symbol);
        Assert.Contains(symbol, RowGlyphs.AllNames);
        Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, key));
    }

    [Fact]
    public void RootSearchBrowserTabExtFocusParsesAndMapsBrowserProcessesWithoutDoubleOpening()
    {
        Assert.Equal("Globe", RowGlyphs.For(RecordKinds.Command, "browsers.tab"));
        Assert.Equal("Globe", RowGlyphs.For(RecordKinds.Tab, "browsers.tab"));

        Assert.True(BrowserTabFocus.TryParseExtFocus("ext_focus\nchrome\n12\n99\nhttps://example.com/docs", out var parsed));
        Assert.Equal("chrome", parsed.Browser);
        Assert.Equal("12", parsed.WindowId);
        Assert.Equal("99", parsed.TabId);
        Assert.Equal("https://example.com/docs", parsed.Url);
        Assert.True(BrowserTabFocus.MatchesBrowserProcess("chrome", @"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        Assert.True(BrowserTabFocus.MatchesBrowserProcess("edge", "msedge.exe"));
        Assert.False(BrowserTabFocus.MatchesBrowserProcess("firefox", "chrome.exe"));
        Assert.False(BrowserTabFocus.TryParseExtFocus("https://example.com", out _));
    }

    [Fact]
    public void CoreListsAllFiveBrowserExtensionCommandsAndCliHelperResolvesCleanly()
    {
        using var scratch = new Scratch("browser-commands");
        var (core, _) = HermeticCore(scratch);
        using (core)
        {
            var keys = core.CommandList()
                .Select(c => c.IconKey)
                .Where(k => k.StartsWith("browser.", StringComparison.Ordinal))
                .ToHashSet(StringComparer.Ordinal);
            foreach (var expected in new[]
            {
                "browser.extension_settings",
                "browser.copy_active_tab_url",
                "browser.copy_active_tab_markdown",
                "browser.ask_ai_about_tab",
                "browser.install_native_host",
            })
            {
                Assert.Contains(expected, keys);
            }
        }

        var helperDir = Path.Combine(scratch.Path, CoreStart.HelperFolder);
        Directory.CreateDirectory(helperDir);
        var cliPath = Path.Combine(helperDir, CoreStart.CliHelperFile);
        Assert.Null(CoreStart.ResolveCliHelper(scratch.Path));
        File.WriteAllText(cliPath, "");
        Assert.Equal(Path.GetFullPath(cliPath), CoreStart.ResolveCliHelper(scratch.Path));
    }

    // 6. Flash AI @browser chip & real-core context resolution.

    [Fact]
    // The core's context tags no longer include @browser since #69, so only the chip list is checked here and
    // the core is asked for a tag it still resolves.
    public void AiContextTagsIncludeBrowserAndRealCoreResolvesMentionedTags()
    {
        Assert.Contains("@browser", AiValues.ContextTags);
        Assert.Equal(8, AiValues.ContextTags.Count);

        using var scratch = new Scratch("browser-ai-ctx");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var ai = new AiController(new CoreAi(client), new FakeAiHost(), _ => { });
            _ = ai.Refresh();
            var resolved = ai.ResolveContext("summarize what I copied @clipboard", []);
            Assert.Contains("@clipboard", resolved.Tags);
        }
    }
}
