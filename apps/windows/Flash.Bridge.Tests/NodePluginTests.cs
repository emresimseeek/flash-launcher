using System.Diagnostics;
using Flash.Core;

namespace Flash.Bridge.Tests;

/// <summary>Real plugin processes on Node. One class, so xUnit runs them one at a time.</summary>
public sealed partial class NodePluginTests
{
    private static readonly TimeSpan _eventWait = TimeSpan.FromSeconds(5);

    // A freed core's plugin process may take this long to be gone: the stop has a grace for a polite exit before it
    // kills, and the reap follows.
    private static readonly TimeSpan _processGoneDeadline = TimeSpan.FromSeconds(5);

    // The plugin may take this long to write its pid: a Node cold start under a loaded gate.
    private static readonly TimeSpan _pidFileDeadline = TimeSpan.FromSeconds(10);

    /// <summary>The absolute Node.js 24.12 or newer the gate resolved. A relative or missing one fails the test, so
    /// the core never falls back to the login-shell probe.</summary>
    private static string FlashNode()
    {
        var node = Environment.GetEnvironmentVariable("FLASH_NODE") ?? "";
        Assert.True(Path.IsPathFullyQualified(node), $"FLASH_NODE must be an absolute Node.js 24.12 or newer, got \"{node}\"");
        return node;
    }

    /// <summary>A text in double quotes with its backslashes and quotes escaped: a TOML basic string and a JavaScript
    /// string alike. Windows paths hold backslashes.</summary>
    private static string Quoted(string text) =>
        "\"" + text.Replace("\\", "\\\\", StringComparison.Ordinal).Replace("\"", "\\\"", StringComparison.Ordinal) + "\"";

    /// <summary>A core in <paramref name="data"/> whose plugins run on the gate's Node.</summary>
    private static Core.Core NodeCore(string data, CoreEvents events)
    {
        var core = new Core.Core(new Core.CoreConfig { DataDir = data, OnEvent = events.Add });
        core.SetSetting("plugins.node", Quoted(FlashNode()));
        return core;
    }

    /// <summary>The block of the plugin's scope once it has answered: the first search finds no rows yet and asks the
    /// plugin, whose reply marks the results stale, and the second search reads them.</summary>
    private static ResultBlock AnsweredBlock(Core.Core core, CoreEvents events, string plugin)
    {
        using (var first = events.Block(core.Search("", SearchScope.Plugin, plugin: plugin)))
        {
            Assert.Equal(0, first.Count);
        }
        Assert.NotNull(events.Next<ResultsStaleEvent>(_eventWait));
        return events.Block(core.Search("", SearchScope.Plugin, plugin: plugin));
    }

    private static List<string> Titles(ResultBlock block) =>
        [.. Enumerable.Range(0, block.Count).Select(i => block.Record(i).Title)];

    private static List<string> ItemKeys(Core.Core core, ResultBlock block) =>
        [.. Enumerable.Range(0, block.Count).Select(i => core.RowItemKey(block.QueryNo, block.BlockNo, (uint)i))];

    private static void CopyTree(string from, string to)
    {
        Directory.CreateDirectory(to);
        foreach (var file in Directory.GetFiles(from))
        {
            File.Copy(file, Path.Combine(to, Path.GetFileName(file)));
        }
        foreach (var dir in Directory.GetDirectories(from))
        {
            CopyTree(dir, Path.Combine(to, Path.GetFileName(dir)));
        }
    }

    /// <summary>A copy of the shipped <c>plugins/uuid</c> whose main also writes its pid into its working
    /// directory.</summary>
    private static string UuidCopy(string name)
    {
        var copy = Path.Combine(SettingsTests.TempDir(name), "uuid");
        CopyTree(Path.Combine(AppContext.BaseDirectory, "plugins", "uuid"), copy);
        File.AppendAllText(
            Path.Combine(copy, "main.ts"),
            "\nimport { writeFileSync } from \"node:fs\";\nwriteFileSync(\"pid\", String(process.pid));\n");
        return copy;
    }

    /// <summary>The pid the plugin wrote, read as soon as the whole number is there.</summary>
    private static int ReadPid(string file)
    {
        var deadline = DateTime.UtcNow + _pidFileDeadline;
        while (DateTime.UtcNow < deadline)
        {
            if (File.Exists(file) && int.TryParse(File.ReadAllText(file), out var pid))
            {
                return pid;
            }
            Thread.Sleep(10);
        }
        throw new TimeoutException("the plugin wrote no pid");
    }

    /// <summary>One plugin row with eight actions: every kind a row can carry, the two runs last.</summary>
    private static string EightActionMain(string path) =>
        $$"""
        const file = {{Quoted(path)}};
        export default {
          query() {
            return [{ id: "r", title: "Eight", actions: [
              { kind: "copyText", title: "Copy", text: "one" },
              { kind: "pasteText", title: "Paste", text: "two" },
              { kind: "openUrl", title: "Open", url: "https://example.com/" },
              { kind: "openFile", title: "Open File", path: file },
              { kind: "revealFile", title: "Reveal", path: file },
              { kind: "setQuery", title: "Search", text: "q2" },
              { kind: "run", title: "Follow", id: "follow" },
              { kind: "run", title: "Again", id: "again" },
            ] }];
          },
          action(_row, act) {
            return act.id === "follow" ? { then: { kind: "copyText", text: "followed" } } : {};
          },
        };

        """;

    [Fact]
    public void NodeTheUuidPluginAnswersItsScopeAndCopiesAUuid()
    {
        var data = SettingsTests.TempDir("node-uuid");
        using var events = new CoreEvents();
        var core = NodeCore(data, events);
        Process plugin;
        using (core)
        {
            core.InstallPlugin(UuidCopy("node-uuid-folder"));
            using var block = AnsweredBlock(core, events, "flash/uuid");
            plugin = Process.GetProcessById(ReadPid(Path.Combine(data, "plugins", "data", "flash_uuid", "pid")));
            // Opens the OS handle now, while the process is alive; the wait below reuses it, so a pid the OS hands out
            // again after the exit is never the one waited on.
            _ = plugin.SafeHandle;
            Assert.Equal(["New UUID", "New ULID-style id"], Titles(block));
            var row = block.Record(0);
            Assert.Equal(9, row.Kind);
            Assert.Equal(Core.Native.NativeMethods.FLASH_PLUGIN_EXTERNAL_ROWS, row.Plugin);
            Assert.Equal("flash/uuid", row.IconKey);
            var keys = ItemKeys(core, block);
            Assert.Equal(["pluginrows:flash/uuid#uuid", "pluginrows:flash/uuid#ulid"], keys);
            var action = core.Activate(block.QueryNo, block.BlockNo, 0);
            Assert.Equal(FlashActionKind.CopyText, action.Kind);
            Assert.Equal([8, 4, 4, 4, 12], action.Argument.Split('-').Select(part => part.Length));
            // The same text again within the same-text window sends nothing: the snapshot keeps each row's key.
            using var third = events.Block(core.Search("", SearchScope.Plugin, plugin: "flash/uuid"));
            Assert.Equal(keys, ItemKeys(core, third));
        }
        using (plugin)
        {
            Assert.True(plugin.WaitForExit(_processGoneDeadline), $"plugin process {plugin.Id} outlived the core");
        }
    }

    [Fact]
    public void NodeAnEightActionRowListsEveryPickAndARunFollowUpArrives()
    {
        using var events = new CoreEvents();
        using var core = NodeCore(SettingsTests.TempDir("node-eight"), events);
        var parent = SettingsTests.TempDir("node-eight-folder");
        var target = Path.Combine(parent, "target.txt");
        File.WriteAllText(target, "target");
        var folder = Path.Combine(parent, "eight");
        Directory.CreateDirectory(folder);
        File.WriteAllText(
            Path.Combine(folder, "plugin.json"),
            """{"id":"me/eight","name":"Eight","version":"1.0.0","api":"1.0","keyword":"eight","runtime":"node","main":"main.mts"}""");
        File.WriteAllText(Path.Combine(folder, "main.mts"), EightActionMain(target));
        core.InstallPlugin(folder);
        using var block = AnsweredBlock(core, events, "me/eight");
        Assert.Equal(["Eight"], Titles(block));
        var entries = core.RowActions(block.QueryNo, block.BlockNo, 0);
        Pick[] picks = [Pick.Primary, Pick.Alternate, Pick.Action3, Pick.Action4, Pick.Action5, Pick.Action6, Pick.Action7, Pick.Action8];
        Assert.Equal(9, entries.Count);
        Assert.All(entries.Take(8), entry => Assert.Equal(RowActionKind.Activate, entry.Kind));
        Assert.Equal(RowActionKind.ConfigurePlugin, entries[8].Kind);
        Assert.Equal(picks, entries.Take(8).Select(entry => entry.Pick));
        FlashAction[] want =
        [
            new(FlashActionKind.CopyText, "one"),
            new(FlashActionKind.PasteText, "two"),
            new(FlashActionKind.OpenUrl, "https://example.com/"),
            new(FlashActionKind.OpenFile, target),
            new(FlashActionKind.RevealFile, target),
            new(FlashActionKind.SetQuery, "q2"),
            new(FlashActionKind.Pending, ""),
        ];
        foreach (var (pick, action) in picks.Zip(want))
        {
            Assert.Equal(action, core.Activate(block.QueryNo, block.BlockNo, 0, pick));
        }
        var followUp = events.Next<PluginActionEvent>(_eventWait);
        Assert.Equal(new PluginActionEvent("me/eight", new FlashAction(FlashActionKind.CopyText, "followed")), followUp);
        Assert.Equal(new FlashAction(FlashActionKind.Pending, ""), core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Action8));
    }

    [Fact]
    public void ScriptCommandRunsEndToEndAndDeliversShowMessage()
    {
        using var events = new CoreEvents();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("script-e2e"), OnEvent = events.Add });
        var folder = Path.Combine(SettingsTests.TempDir("script-e2e-folder"), "hello");
        Directory.CreateDirectory(folder);
        var sh = Path.Combine(folder, "hello.sh");
        File.WriteAllText(
            sh,
            "#!/bin/sh\n# @flash.schemaVersion 1\n# @flash.title Say Hello\n# @flash.mode compact\n# @flash.keyword sayhello\necho script-wrapper-ok\n");
        if (!OperatingSystem.IsWindows())
        {
            File.SetUnixFileMode(
                sh,
                UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute
                    | UnixFileMode.GroupRead | UnixFileMode.GroupExecute
                    | UnixFileMode.OtherRead | UnixFileMode.OtherExecute);
        }
        File.WriteAllText(
            Path.Combine(folder, "hello.cmd"),
            "@echo off\r\nREM @flash.schemaVersion 1\r\nREM @flash.title Say Hello\r\nREM @flash.mode compact\r\nREM @flash.keyword sayhello\r\necho script-wrapper-ok\r\n");

        core.ScriptsInstall(folder);
        var list = core.Plugins();
        Assert.Single(list);
        Assert.True(list[0].IsScripts);

        using var block = events.Block(core.Search("sayhello"));
        Assert.Equal(["Say Hello"], Titles(block));
        Assert.Equal(10, block.Record(0).Kind);

        Assert.Equal(new FlashAction(FlashActionKind.Pending, ""), core.Activate(block.QueryNo, block.BlockNo, 0));
        var followUp = events.Next<PluginActionEvent>(_eventWait);
        Assert.NotNull(followUp);
        Assert.Equal(new FlashAction(FlashActionKind.ShowMessage, "script-wrapper-ok"), followUp.Action);
    }
}
