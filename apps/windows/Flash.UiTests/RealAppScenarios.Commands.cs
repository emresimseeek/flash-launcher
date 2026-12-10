using System.Diagnostics;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

public sealed partial class RealAppScenarios
{
    // The eight items the empty-state step pins by hand: commands the core always has and one app every Windows 11
    // install has. None of them runs during the step.
    private static readonly string[] _pins =
    [
        "commands:clipboard.history",
        "commands:flash.settings",
        "commands:flash.reload_apps",
        "commands:flash.quit",
        "commands:system.lock",
        "commands:system.sleep",
        "commands:system.empty_trash",
        "apps:Microsoft.Paint_8wekyb3d8bbwe!App",
    ];

    // The core's Windows command titles and the names it hands the runner for them.
    private static readonly (string Title, string Name)[] _systemCommands =
    [
        ("Lock", "lock"),
        ("Sleep", "sleep"),
        ("Empty Recycle Bin", "empty_trash"),
        ("Restart", "restart"),
        ("Shut Down", "shut_down"),
        ("Sign Out", "log_out"),
        ("Start Screen Saver", "screen_saver"),
        ("Turn Off Display", "sleep_displays"),
        ("Eject All Disks", "eject_all"),
    ];

    // A hand edit of config.toml pins eight items; the next show draws them under "Pinned" from the
    // home built after the edit, and the show budgets hold with them on screen.
    private static string ShortcutToWindowWithEmptyState(AppUnderTest app)
    {
        var config = Path.Combine(app.Scratch, "data", "config.toml");
        var before = app.Lines().Count;
        SetHomePins(config, _pins);
        var home = WaitFor(() => app.Lines().Skip(before).LastOrDefault(l => l.StartsWith("home ", StringComparison.Ordinal) && AppUnderTest.Field(l, "pinned") == "8"), TimeSpan.FromSeconds(5));
        Assert.True(home is not null, $"no home with eight pins within 5 s (last home line: {app.Lines().LastOrDefault(l => l.StartsWith("home ", StringComparison.Ordinal))})");

        var times = new List<double>();
        var uia = new UiaReader();
        var headerSeen = false;
        var rowsSeen = 0;
        List<string> pinned = [];
        for (var i = 0; i < 11; i++)
        {
            var lines = app.Lines().Count;
            var t0 = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
            var show = app.WaitForLine("show t_handler", _visibleWithin, lines);
            Assert.True(show is not null, $"show {i}: no frame within 2 s");
            var frame = long.Parse(AppUnderTest.Field(show!, "t_frame")!, System.Globalization.CultureInfo.InvariantCulture);
            times.Add((frame - t0) * 1000.0 / Stopwatch.Frequency);
            if (i == 0)
            {
                var window = app.PanelWindow;
                headerSeen = WaitFor(() => uia.Exists(window, "flash.header.pinned") ? "yes" : null) is not null;
                var names = uia.Rows(window, "flash.results").Select(r => r.Name).ToList();
                rowsSeen = names.Count(n => n is not ("Pinned" or "Suggested" or Flash.Kit.Launcher.HomeLayout.ColdStartHint));
                // Only the rows between the two headers are pins: suggested rows must not stand in for them.
                pinned = [.. names.SkipWhile(n => n != "Pinned").Skip(1).TakeWhile(n => n is not ("Suggested" or Flash.Kit.Launcher.HomeLayout.ColdStartHint))];
            }
            Thread.Sleep(300);
            HideWithEscape(app);
            Thread.Sleep(300);
        }
        var warm = times.Skip(1).Order().ToArray();
        var median = (warm[4] + warm[5]) / 2;
        Assert.True(headerSeen, "the \"Pinned\" header is not in the panel");
        // The list shows at most the visible row count; the eight pins fit.
        Assert.True(rowsSeen >= _pins.Length, $"{rowsSeen} rows are listed, eight pins expected");
        string[] expected =
        [
            "Clipboard History", "Flash Settings", "Reload Apps", "Quit Flash",
            .. new[] { "lock", "sleep", "empty_trash" }.Select(name => _systemCommands.Single(c => c.Name == name).Title),
            "Paint",
        ];
        Assert.True(pinned.Order().SequenceEqual(expected.Order()), $"the rows under \"Pinned\" are not the eight pins ({string.Join(", ", pinned)})");
        Assert.True(times[0] <= FirstShowBudgetMs, $"first show {times[0]:F1} ms > {FirstShowBudgetMs} ms");
        Assert.True(median <= WarmMedianBudgetMs, $"warm median {median:F1} ms > {WarmMedianBudgetMs} ms");
        Assert.True(warm[^1] <= WarmMaxBudgetMs, $"warm max {warm[^1]:F1} ms > {WarmMaxBudgetMs} ms");
        return $"first={times[0]:F1} median={median:F1} max={warm[^1]:F1} rows={rowsSeen} home_ns={AppUnderTest.Field(home!, "t_ns")}";
    }

    // Every system command reaches the runner by its name. The launch asserted the recording runner,
    // which writes the name and performs nothing, so this never locks or shuts down the PC.
    private static string SystemCommandsRouteToRunner(AppUnderTest app)
    {
        var ready = app.Lines().FirstOrDefault(l => l.StartsWith("ready ", StringComparison.Ordinal));
        Assert.True(ready is not null, "no ready line");
        AppUnderTest.AssertSafe(ready!);
        var uia = new UiaReader();
        var times = new List<string>();
        foreach (var (title, name) in _systemCommands)
        {
            ShowFocused(app, uia);
            var window = app.PanelWindow;
            KeySender.Type(title);
            // The owner's apps could outrank a command: Enter only once the command is row 0.
            Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == title && r[0].Selected ? "yes" : null) is not null,
                $"\"{title}\" is not row 0 (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
            var before = app.Lines().Count;
            var watch = Stopwatch.StartNew();
            KeySender.Press(VIRTUAL_KEY.VK_RETURN);
            var line = app.WaitForLine($"system {name}", TimeSpan.FromSeconds(2), before);
            Assert.True(line == $"system {name}", $"{title}: no \"system {name}\" line within 2 s");
            Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, $"{title}: the panel did not hide");
            times.Add($"{name}={watch.ElapsedMilliseconds}");
        }
        return string.Join(' ', times);
    }

    // The pins line under [home] is replaced (or added); the core reloads a saved edit by itself.
    private static void SetHomePins(string config, IReadOnlyList<string> pins)
    {
        var value = $"pins = [{string.Join(", ", pins.Select(p => $"\"{p}\""))}]";
        var lines = File.Exists(config) ? File.ReadAllLines(config).ToList() : [];
        var section = lines.FindIndex(l => l.Trim() == "[home]");
        if (section < 0)
        {
            lines.Add("");
            lines.Add("[home]");
            lines.Add(value);
        }
        else
        {
            var end = lines.FindIndex(section + 1, l => l.TrimStart().StartsWith('['));
            end = end < 0 ? lines.Count : end;
            for (var i = end - 1; i > section; i--)
            {
                if (lines[i].TrimStart().StartsWith("pins", StringComparison.Ordinal))
                {
                    lines.RemoveAt(i);
                }
            }
            lines.Insert(section + 1, value);
        }
        File.WriteAllLines(config, lines);
    }
}
