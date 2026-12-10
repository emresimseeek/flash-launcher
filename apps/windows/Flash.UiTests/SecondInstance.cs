using System.Globalization;

namespace Flash.UiTests;

/// <summary>
/// A helper Flash on its own scratch folder with its own rare launcher combo, so it never holds
/// Alt+Space and never meets the main instance's single-instance key. Its snippet is written through
/// the real core before launch; it is ended by the process id its start returned.
/// </summary>
internal static class SecondInstance
{
    /// <summary>The keyword every helper's one snippet uses; nothing the suite types otherwise contains it.</summary>
    public const string Keyword = ";flh";

    /// <summary>The text that keyword expands to.</summary>
    public const string Text = "flash helper";

    /// <summary>
    /// Starts a helper and checks its ready line: the three safety switches, its own combo registered,
    /// and the watcher state it was asked for. A data folder given outside the scratch folder makes its
    /// parent the folder the launch's file roots must lie in, so a helper can index a fixture another
    /// instance made.
    /// </summary>
    public static AppUnderTest Start(string aumid, string scratch, string combo, bool watchers, bool snippet = true, string extra = "", string[]? roots = null, string? dataDir = null)
    {
        Directory.CreateDirectory(scratch);
        var data = dataDir ?? Path.Combine(scratch, "data");
        if (snippet)
        {
            // The core creates the data folder and config.toml on first open, so the combo is
            // written into the file it made.
            using var core = new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = data, OnEvent = _ => { } });
            _ = core.AddSnippet("flhelper", Keyword, Text);
        }
        WriteLauncherCombo(data, combo);
        if (roots is not null)
        {
            FileFixture.WriteRoots(data, roots);
        }
        var arguments = AppUnderTest.Arguments(scratch, data) + (watchers ? " --watchers on" : " --watchers off") + (extra.Length > 0 ? " " + extra : "");
        var app = AppUnderTest.Start(aumid, scratch, arguments);
        try
        {
            var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
            Assert.True(ready is not null, $"helper {Path.GetFileName(scratch)}: no ready line within 10 s");
            // Before it is measured: a helper that dropped a safety switch is never used.
            AppUnderTest.AssertSafe(ready!);
            Assert.Equal(app.Pid.ToString(CultureInfo.InvariantCulture), AppUnderTest.Field(ready!, "pid"));
            // An off helper that still ran its watchers would make every on-minus-off budget pass on nothing.
            Assert.True(AppUnderTest.Field(ready!, "watchers") == (watchers ? "on" : "off"), $"helper {Path.GetFileName(scratch)}: watchers={AppUnderTest.Field(ready!, "watchers")}, asked {(watchers ? "on" : "off")}");
            Assert.True(AppUnderTest.Field(ready!, "hotkey") == "0", $"helper {Path.GetFileName(scratch)}: its combo {combo} was not registered (error {AppUnderTest.Field(ready!, "hotkey")})");
            Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "helper: no settled line within 30 s");
            // A relaunch on a folder that already holds the snippet starts the watcher too.
            if (watchers)
            {
                var keys = app.WaitForLine("keys watcher=", TimeSpan.FromSeconds(5));
                Assert.True(keys is not null && AppUnderTest.Field(keys, "watcher") != "none", "helper: the key watcher did not start for its snippet");
            }
            return app;
        }
        catch
        {
            app.Dispose();
            throw;
        }
    }

    /// <summary>Sets the launcher combo in a data folder's config.toml, creating the file when the core did not.</summary>
    public static void WriteLauncherCombo(string data, string combo) => WriteCommandsLine(data, "launcher_hotkey", $"\"{combo}\"");

    /// <summary>
    /// The two command hotkeys the main instance runs with: rare combos on commands whose runs the
    /// recording runner only records, so the idle steps measure them registered and a step can fire one.
    /// </summary>
    public const string CommandHotkeys = "{ \"commands:system.screen_saver\" = \"ctrl+alt+shift+F9\", \"commands:system.sleep_displays\" = \"ctrl+alt+shift+F8\" }";

    /// <summary>
    /// Seeds a fresh scratch folder's config.toml with the command hotkeys: the real core writes its
    /// own file first, so every other line stays the core's.
    /// </summary>
    public static void SeedCommandHotkeys(string scratch)
    {
        var data = Path.Combine(scratch, "data");
        Directory.CreateDirectory(data);
        using (new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = data, OnEvent = _ => { } }))
        {
        }
        WriteCommandsLine(data, "hotkeys", CommandHotkeys);
    }

    // One key of [commands]: its default line (commented or not) is replaced, else a line is added
    // under the section.
    private static void WriteCommandsLine(string data, string key, string value)
    {
        Directory.CreateDirectory(data);
        var config = Path.Combine(data, "config.toml");
        var lines = File.Exists(config) ? File.ReadAllLines(config).ToList() : [];
        var index = lines.FindIndex(l => l.TrimStart('#', ' ').StartsWith(key + " ", StringComparison.Ordinal) || l.TrimStart('#', ' ').StartsWith(key + "=", StringComparison.Ordinal));
        if (index >= 0)
        {
            lines[index] = $"{key} = {value}";
        }
        else
        {
            var section = lines.FindIndex(l => l.Trim() == "[commands]");
            if (section < 0)
            {
                lines.Add("[commands]");
                section = lines.Count - 1;
            }
            lines.Insert(section + 1, $"{key} = {value}");
        }
        File.WriteAllLines(config, lines);
    }

    /// <summary>Removes a helper's scratch folder; a file still held by an exiting process is left.</summary>
    public static void Remove(string scratch)
    {
        try
        {
            Directory.Delete(scratch, recursive: true);
        }
        catch (IOException)
        {
            // The next run uses a new folder.
        }
    }
}
