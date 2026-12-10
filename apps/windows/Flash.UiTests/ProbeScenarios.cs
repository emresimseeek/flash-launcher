namespace Flash.UiTests;

/// <summary>
/// Measurements that are not gate steps: each runs only when FLASH_UI_PROBE names it, writes its
/// numbers to the console and ends every Flash it started. None of them sends a key or a click.
/// </summary>
public sealed class ProbeScenarios
{
    // StartupTaskState.Disabled and Enabled.
    private const string Disabled = "0";
    private const string Enabled = "2";

    [Fact]
    public void RunsTheNamedProbe()
    {
        var probe = Environment.GetEnvironmentVariable("FLASH_UI_PROBE");
        var aumid = Environment.GetEnvironmentVariable("FLASH_UI_APP");
        if (string.IsNullOrEmpty(probe) || string.IsNullOrEmpty(aumid))
        {
            return;
        }
        var scratchRoot = Environment.GetEnvironmentVariable("FLASH_UI_SCRATCH");
        Assert.False(string.IsNullOrEmpty(scratchRoot), "FLASH_UI_SCRATCH is not set");
        var problem = Preflight.Problem(scratchRoot!);
        Assert.True(problem is null, problem);
        Assert.True(probe is "startup" or "startup-state", $"no probe is named {probe}");
        if (probe == "startup-state")
        {
            var state = ReadState(aumid!, scratchRoot!, "read");
            Console.WriteLine("startup_state=" + state);
            if (Environment.GetEnvironmentVariable("FLASH_UI_PROBE_OUT") is { Length: > 0 } output)
            {
                File.WriteAllText(output, state + "\n");
            }
            return;
        }
        EnableAndDisable(aumid!, scratchRoot!);
    }

    // The login task must really be read, so these launches alone leave out the fake login item; the
    // recording runner and the memory store stay and are checked before any probe line is trusted.
    private static string ProbeArguments(string scratch, string probe) =>
        AppUnderTest.Arguments(scratch).Replace(" --no-login-item", "", StringComparison.Ordinal) + " " + probe;

    private static void AssertRunnerAndStore(AppUnderTest app)
    {
        var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
        Assert.True(ready is not null, "the probe launch wrote no ready line within 10 s");
        Assert.True(AppUnderTest.Field(ready!, "runner") == "record", "the probe launch did not pass runner=record");
        Assert.True(AppUnderTest.Field(ready!, "files_scratch") == "1", "the probe launch would index files outside its scratch folder");
        Assert.True(AppUnderTest.Field(ready!, "settings_store") == "memory", "the probe launch did not pass settings_store=memory");
    }

    // The task's state now, through a launch that only reads it ("read") or also turns an Enabled task
    // off ("off"); the value is the state before any change.
    private static string ReadState(string aumid, string scratchRoot, string mode)
    {
        var scratch = Path.Combine(scratchRoot, $"probe-state-{mode}-{DateTime.Now:yyyyMMdd-HHmmss}");
        string? line;
        try
        {
            using var app = AppUnderTest.Start(aumid, scratch, ProbeArguments(scratch, "--probe-startup-state " + mode));
            // The state line first: the app reads (and in "off" mode turns off) the login task at launch,
            // so a failed assert must not end it before that work is done.
            line = app.WaitForLine("probe startup state ", TimeSpan.FromSeconds(20));
            AssertRunnerAndStore(app);
        }
        finally
        {
            // Also after a failed assert; the Flash it started has ended by then.
            SecondInstance.Remove(scratch);
        }
        Assert.True(line is not null && AppUnderTest.Field(line, "initial") is not null, $"the login task's state was not read ({line})");
        return AppUnderTest.Field(line!, "initial")!;
    }

    private static void EnableAndDisable(string aumid, string scratchRoot)
    {
        var scratch = Path.Combine(scratchRoot, "probe-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", System.Globalization.CultureInfo.InvariantCulture));
        List<string> lines = [];
        Exception? launchProblem = null;
        try
        {
            using var app = AppUnderTest.Start(aumid, scratch, ProbeArguments(scratch, "--probe-startup-task"));
            // The app starts the enable and its disable at launch, whatever the ready line does: a failed
            // assert is kept until the probe's own lines are read and the recovery below has run.
            try
            {
                AssertRunnerAndStore(app);
            }
            catch (Exception e)
            {
                launchProblem = e;
            }
            // Long enough for the system's own answer: ending Flash between the enable and its disable
            // would leave the owner's login task on.
            var watch = System.Diagnostics.Stopwatch.StartNew();
            while (watch.Elapsed < TimeSpan.FromSeconds(60))
            {
                lines = [.. app.Lines().Where(l => l.StartsWith("probe startup", StringComparison.Ordinal))];
                if (lines.Any(l => l.Contains("final=", StringComparison.Ordinal) || l.Contains(" error ", StringComparison.Ordinal)))
                {
                    break;
                }
                Thread.Sleep(50);
            }
        }
        finally
        {
            SecondInstance.Remove(scratch);
        }
        foreach (var line in lines)
        {
            Console.WriteLine("probe line: " + line);
        }
        var initial = lines.FirstOrDefault(l => l.StartsWith("probe startup initial=", StringComparison.Ordinal));
        var final = lines.LastOrDefault(l => l.Contains("final=", StringComparison.Ordinal));
        if (final is null && initial is not null && AppUnderTest.Field(initial, "initial") == Disabled)
        {
            // This probe may have turned the task on and been cut short before its own disable: a
            // second launch turns it off again, which is the state this probe found.
            var before = ReadState(aumid, scratchRoot, "off");
            Assert.Fail($"the probe wrote no final state; the login task was {(before == Enabled ? "on and is turned off again" : $"in state {before}")}");
        }
        if (launchProblem is not null)
        {
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Throw(launchProblem);
        }
        Assert.True(initial is not null, "no initial state was written");
        Assert.True(final is not null, "no final state was written");
        Assert.Equal(AppUnderTest.Field(initial!, "initial"), AppUnderTest.Field(final!, "final"));
    }
}
