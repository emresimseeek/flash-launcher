using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class PluginsTests
{
    private static readonly TimeSpan _eventWait = TimeSpan.FromSeconds(5);

    /// <summary>A plugin folder under <paramref name="parent"/> with a Node main that answers nothing; no test here
    /// starts it.</summary>
    internal static string PluginFolder(string parent, string id, string name, string keyword, string main = "export default {};\n")
    {
        var folder = Path.Combine(parent, id.Replace('/', '_'));
        Directory.CreateDirectory(folder);
        File.WriteAllText(
            Path.Combine(folder, "plugin.json"),
            $$"""{"id":"{{id}}","name":"{{name}}","version":"1.0.0","description":"A test plugin","api":"1.0","keyword":"{{keyword}}","runtime":"node","main":"main.mts"}""");
        File.WriteAllText(Path.Combine(folder, "main.mts"), main);
        return folder;
    }

    private static void PluginsChanged(CoreEvents events) =>
        Assert.NotNull(events.Next<PluginsChangedEvent>(_eventWait));

    [Fact]
    public unsafe void TheNewNumbersAndLayoutsMatchTheNativeSide()
    {
        Assert.Equal(64, sizeof(Native.FlashPluginRecord));
        Assert.Equal(88, sizeof(Native.FlashPluginRecordV2));
        Assert.Equal(24, sizeof(Native.FlashPluginReviewRecord));
        Assert.Equal(64, sizeof(Native.FlashPluginSettingRecord));
        Assert.Equal(32, sizeof(Native.FlashPluginEntryRecord));
        Assert.Equal(56, sizeof(Native.FlashPluginActionEvent));
        Assert.Equal(40, sizeof(Native.FlashPluginMenuItemRecord));
        var e = default(Native.FlashPluginActionEvent);
        Assert.Equal(8, (int)((byte*)&e.plugin - (byte*)&e));
        Assert.Equal(24, (int)((byte*)&e.action - (byte*)&e));
        Assert.Equal(9, Native.NativeMethods.FLASH_PLUGIN_EXTERNAL);
        Assert.Equal(10, Native.NativeMethods.FLASH_PLUGIN_EXTERNAL_ROWS);
        Assert.Equal(1u, Native.NativeMethods.FLASH_PLUGIN_FLAG_RUNNING);
        Assert.Equal(2u, Native.NativeMethods.FLASH_PLUGIN_FLAG_SCRIPTS);
        Assert.Equal(4u, Native.NativeMethods.FLASH_PLUGIN_FLAG_BOX);
        Assert.Equal(8u, Native.NativeMethods.FLASH_PLUGIN_FLAG_GIT);
        Assert.Equal((ulong)CoreFeatures.PluginSecrets, Native.NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_SECRETS);
        Assert.Equal(8, (int)Native.FlashRecordKind.Plugin);
        Assert.Equal(9, (int)Native.FlashRecordKind.PluginItem);
        Assert.Equal(7u, (uint)Native.FlashEventKind.PluginAction);
        Assert.Equal(8u, (uint)Native.FlashEventKind.PluginsChanged);
        Assert.Equal(13u, (uint)Native.FlashEventKind.PluginSecretsWanted);
        Assert.Equal(12u, (uint)Native.FlashListKind.Plugins);
        Assert.Equal(28u, (uint)Native.FlashListKind.PluginReview);
        Assert.Equal(29u, (uint)Native.FlashListKind.PluginSettings);
        Assert.Equal(30u, (uint)Native.FlashListKind.PluginEntries);
        Assert.Equal(14u, (uint)FlashActionKind.OpenPlugin);
        Assert.Equal(15u, (uint)FlashActionKind.SetQuery);
        Assert.Equal(16u, (uint)FlashActionKind.Pending);
        Assert.Equal(18u, (uint)FlashActionKind.CopyImage);
        Assert.Equal(19u, (uint)FlashActionKind.CopyFile);
        Assert.Equal(49u, (uint)FlashActionKind.OpenPluginSettings);
        Assert.Equal(50u, (uint)RowActionKind.ConfigurePlugin);
        Assert.Equal(10u, (uint)PluginState.Loading);
        Assert.Equal(11u, (uint)PluginState.Preparing);
        Assert.Equal(12u, (uint)PluginState.NoBox);
        Assert.Equal(13u, (uint)PluginState.NeedsSetup);
        Assert.Equal(14u, (uint)PluginState.OtherOs);
        foreach (var state in Enum.GetValues<PluginState>())
        {
            Assert.Equal(state.ToString(), ((Native.FlashPluginState)(uint)state).ToString());
        }
        Assert.Equal(Enum.GetValues<PluginState>().Length, Enum.GetValues<Native.FlashPluginState>().Length);
    }

    [Fact]
    public void AnUnknownActionKindPassesThroughWithoutAThrow()
    {
        var action = FlashAction.FromNative(999, "x");
        Assert.Equal(999u, (uint)action.Kind);
        Assert.False(Enum.IsDefined(action.Kind));
        Assert.Equal("x", action.Argument);
    }

    [Fact]
    public unsafe void APluginActionPayloadIsCopiedOutOfTheBorrowedBytes()
    {
        var plugin = "me/x"u8.ToArray();
        var arg = "q2"u8.ToArray();
        PluginActionEvent copied;
        fixed (byte* p = plugin)
        fixed (byte* a = arg)
        {
            var native = new Native.FlashPluginActionEvent
            {
                struct_size = (uint)sizeof(Native.FlashPluginActionEvent),
                plugin = new Native.FlashStr { ptr = p, len = (nuint)plugin.Length },
                action = new Native.FlashAction
                {
                    kind = (uint)FlashActionKind.SetQuery,
                    arg = new Native.FlashStr { ptr = a, len = (nuint)arg.Length },
                },
            };
            copied = PluginActionEvent.Copy(&native);
        }
        // The borrowed bytes change after the callback; the copy must not.
        Array.Fill(plugin, (byte)0x5A);
        Array.Fill(arg, (byte)0x5A);
        Assert.Equal(new PluginActionEvent("me/x", new FlashAction(FlashActionKind.SetQuery, "q2")), copied);
    }

    [Fact]
    public void AnInstallListsThePluginAndEachChangeFiresPluginsChanged()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("plugins-install"), OnEvent = events.Add });
        Assert.Empty(core.Plugins());
        var folder = PluginFolder(SettingsTests.TempDir("plugins-install-folders"), "me/gadget", "Gadget Box", "gb");
        core.InstallPlugin(folder);
        PluginsChanged(events);
        var installed = new InstalledPlugin(PluginState.Ready, false, "me/gadget", "Gadget Box", "gb", "A test plugin", folder, "", "", Version: "1.0.0");
        Assert.Equal([installed], core.Plugins());
        core.SetPluginEnabled("me/gadget", false);
        PluginsChanged(events);
        var off = Assert.Single(core.Plugins());
        Assert.Equal(PluginState.Off, off.State);
        Assert.Equal("Turned off", off.Detail);
        core.SetPluginEnabled("me/gadget", true);
        Assert.Equal([installed], core.Plugins());
        core.RemovePlugin("me/gadget");
        PluginsChanged(events);
        Assert.Empty(core.Plugins());
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RemovePlugin("me/gadget")).Kind);
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.SetPluginEnabled("me/none", true)).Kind);
    }

    [Fact]
    public void ARefusedInstallNamesTheFieldNeverThePath()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("plugins-refused"), OnEvent = events.Add });
        var parent = SettingsTests.TempDir("plugins-refused-folders");
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.InstallPlugin(parent)).Kind);
        var folder = PluginFolder(parent, "Not An Id", "Bad", "bad");
        var refused = Assert.Throws<FlashException>(() => core.InstallPlugin(folder));
        Assert.Equal(FlashErrorKind.InvalidArgument, refused.Kind);
        Assert.Contains("id", refused.Message, StringComparison.Ordinal);
        Assert.DoesNotContain(folder, refused.Message, StringComparison.Ordinal);
        Assert.Empty(core.Plugins());
    }

    [Fact]
    public void APluginScopeSearchNeedsAPluginAndAnUnknownOneAnswersEmpty()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("plugins-scope"), OnEvent = events.Add });
        var missing = Assert.Throws<FlashException>(() => core.Search("x", SearchScope.Plugin));
        Assert.Equal(FlashErrorKind.InvalidArgument, missing.Kind);
        using (var block = events.Block(core.Search("x", SearchScope.Plugin, plugin: "me/none")))
        {
            Assert.Equal(0, block.Count);
        }
        // Other scopes ignore the field.
        events.Block(core.Search("x", plugin: "me/none")).Dispose();
    }

    // Root-searched by its name, not its keyword, so nothing prewarms and no Node starts.
    [Fact]
    public void AnEntryRowFoundByNameActivatesToOpenPlugin()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("plugins-entry"), OnEvent = events.Add });
        core.InstallPlugin(PluginFolder(SettingsTests.TempDir("plugins-entry-folders"), "me/gadget", "Gadget Box", "gb"));
        var (shown, rows) = CommandsTests.Rows(core, events, "gadget box");
        var index = rows.FindIndex(r => r.Title == "Gadget Box");
        Assert.True(index >= 0, "no entry row for the plugin");
        Assert.Equal(8, rows[index].Kind);
        Assert.Equal(Native.NativeMethods.FLASH_PLUGIN_EXTERNAL, rows[index].Plugin);
        Assert.Equal("me/gadget", rows[index].IconKey);
        Assert.Equal(new FlashAction(FlashActionKind.OpenPlugin, "me/gadget\n"), core.Activate(shown.QueryNo, shown.BlockNo, (uint)index));
        Assert.False(Assert.Single(core.Plugins()).IsRunning);
    }

    [Fact]
    public void ReviewApproveSettingsSecretsAndEntriesRoundTrip()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("plugins-trust-cs"), OnEvent = events.Add, Features = CoreFeatures.PluginSecrets });
        var folder = Path.Combine(SettingsTests.TempDir("plugins-trust-cs-folder"), "echo");
        Directory.CreateDirectory(folder);
        File.WriteAllText(
            Path.Combine(folder, "plugin.json"),
            """
            {
              "id": "demo/echo",
              "name": "Echo",
              "version": "2.0.0",
              "author": "Tester",
              "api": "1.0",
              "keyword": "ec",
              "runtime": "node",
              "main": "main.mjs",
              "settings": [
                {"key": "prefix", "title": "Prefix", "type": "text", "required": true},
                {"key": "token", "title": "Token", "type": "secret", "required": false}
              ]
            }
            """);
        File.WriteAllText(Path.Combine(folder, "main.mjs"), "export default {};\n");

        var review = core.ReviewPlugin(folder);
        var hash = Assert.Single(review, r => r.Part == ReviewPart.Hash).Text;
        Assert.StartsWith("blake3:", hash, StringComparison.Ordinal);

        core.ApprovePlugin(folder, hash);
        var plugin = Assert.Single(core.Plugins());
        Assert.Equal(PluginState.NeedsSetup, plugin.State);
        Assert.Equal("2.0.0", plugin.Version);
        Assert.Equal("Tester", plugin.Author);
        Assert.Equal("", plugin.Source);

        var settings = core.PluginSettings("demo/echo");
        Assert.Equal(2, settings.Count);
        Assert.Equal("prefix", settings[0].Key);
        Assert.True(settings[0].IsRequired);
        Assert.False(settings[0].IsSet);

        core.SetPluginSetting("demo/echo", "prefix", "\"hello\"");
        core.ProvidePluginSecret("demo/echo", "token", "sec-12345678");

        var entry = Assert.Single(core.PluginEntries("demo/echo"));
        Assert.Equal("plugins:demo/echo", entry.ItemKey);
        Assert.Equal("Echo", entry.Title);
    }
}
