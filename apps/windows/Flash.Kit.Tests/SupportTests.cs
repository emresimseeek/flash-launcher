using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class SupportTests
{
    [Fact]
    public void ArgumentsSplitOnSpacesAndKeepQuotedValues()
    {
        Assert.Equal(["--data-dir", @"C:\a b\data", "--timing-file", @"C:\t.log"],
            LaunchArguments.Split(@"--data-dir ""C:\a b\data""   --timing-file C:\t.log "));
        Assert.Empty(LaunchArguments.Split(null));
        Assert.Empty(LaunchArguments.Split("   "));
        Assert.Equal([""], LaunchArguments.Split("\"\""));
    }

    [Fact]
    public void LaunchArgumentsOnlyWithTimingFile()
    {
        var without = LaunchArguments.Parse("--settings-store memory --system-runner record --no-login-item --probe-pasteboard --last-seen-version 0.1.0 --release-notes n --data-dir d");
        Assert.False(without.SettingsInMemory);
        Assert.False(without.RecordSystemCommands);
        Assert.False(without.NoLoginItem);
        Assert.False(without.ProbePasteboard);
        Assert.Null(without.LastSeenVersion);
        Assert.Null(without.ReleaseNotes);
        Assert.False(without.IsTestLaunch);
        Assert.False(without.MemoryStores);
        Assert.False(without.FakeLoginItem);
        Assert.Equal("d", without.DataDir);

        Assert.False(LaunchArguments.Parse("--probe-startup-task").ProbeStartupTask);
        Assert.Null(LaunchArguments.Parse("--probe-startup-state off").ProbeStartupState);
        Assert.Equal("off", LaunchArguments.Parse("--timing-file t --probe-startup-state off").ProbeStartupState);
        Assert.Equal("read", LaunchArguments.Parse("--timing-file t --probe-startup-state read").ProbeStartupState);
        Assert.Null(LaunchArguments.Parse("--timing-file t --probe-startup-state on").ProbeStartupState);
        Assert.Null(LaunchArguments.Parse("--timing-file t --probe-startup-state off --no-login-item").ProbeStartupState);
        Assert.True(LaunchArguments.Parse("--timing-file t --probe-startup-task").ProbeStartupTask);
        // The fake login item wins: a probe of the real one never runs beside it.
        Assert.False(LaunchArguments.Parse("--timing-file t --probe-startup-task --no-login-item").ProbeStartupTask);
        var with = LaunchArguments.Parse("--timing-file t --settings-store memory --system-runner record --no-login-item --probe-pasteboard --last-seen-version 0.1.0 --release-notes n");
        Assert.True(with.SettingsInMemory);
        Assert.True(with.RecordSystemCommands);
        Assert.True(with.NoLoginItem);
        Assert.True(with.ProbePasteboard);
        Assert.Equal("0.1.0", with.LastSeenVersion);
        Assert.Equal("n", with.ReleaseNotes);
        Assert.Equal("t", with.TimingFile);

        var watchers = "--watchers off --welcome show --settings show --probe-expect-keys k --probe-stall-keys 50";
        var plain = LaunchArguments.Parse(watchers);
        Assert.False(plain.WatchersOff);
        Assert.False(plain.WelcomeShow);
        Assert.False(plain.SettingsShow);
        Assert.Null(plain.ProbeExpectKeys);
        Assert.Equal(0, plain.ProbeStallKeys);
        var timed = LaunchArguments.Parse("--timing-file t " + watchers);
        Assert.True(timed.WatchersOff);
        Assert.True(timed.WelcomeShow);
        Assert.True(timed.SettingsShow);
        Assert.Equal("k", timed.ProbeExpectKeys);
        Assert.Equal(50, timed.ProbeStallKeys);
    }

    [Fact]
    public void SafetyFieldsNameEachSwitchOrItsAbsence()
    {
        var all = LaunchArguments.Parse("--timing-file t --system-runner record --settings-store memory --no-login-item");
        Assert.Equal("runner=record settings_store=memory login_item=fake", all.SafetyFields());
        Assert.True(all.MemoryStores);
        Assert.True(all.FakeLoginItem);
        Assert.Equal("runner=unset settings_store=memory login_item=fake", LaunchArguments.Parse("--timing-file t --settings-store memory --no-login-item").SafetyFields());
        Assert.Equal("runner=record settings_store=unset login_item=fake", LaunchArguments.Parse("--timing-file t --system-runner record --no-login-item").SafetyFields());
        Assert.Equal("runner=record settings_store=memory login_item=unset", LaunchArguments.Parse("--timing-file t --system-runner record --settings-store memory").SafetyFields());
    }

    [Fact]
    public void UnknownArgumentsAreIgnored()
    {
        var s = LaunchArguments.Parse("--frobnicate x --cache-dir c -v");
        Assert.Equal("c", s.CacheDir);
        Assert.Null(s.DataDir);
        Assert.Null(s.TimingFile);
    }

    [Fact]
    public void FlagWithoutValueIsIgnored()
    {
        Assert.Null(LaunchArguments.Parse("--data-dir").DataDir);
        Assert.Null(LaunchArguments.Parse("--data-dir --cache-dir c").DataDir);
        Assert.Equal("c", LaunchArguments.Parse("--data-dir --cache-dir c").CacheDir);
    }

    [Fact]
    public void DataPathsDefaultToThePackageFolders()
    {
        var local = Path.Combine(Path.GetTempPath(), "pkg", "LocalState");
        var cache = Path.Combine(Path.GetTempPath(), "pkg", "LocalCache");
        var paths = DataPaths.Resolve(local, cache, new LaunchSwitches());
        Assert.Equal(local, paths.Data);
        Assert.Equal(Path.Combine(local, "logs"), paths.Logs);
        Assert.Equal(Path.Combine(cache, "ui-state.json"), paths.UiState);
        Assert.Equal(Path.Combine(cache, "icons"), paths.Icons);

        var scratch = Path.Combine(Path.GetTempPath(), "scratch");
        var switched = DataPaths.Resolve(local, cache, new LaunchSwitches { DataDir = Path.Combine(scratch, "data"), CacheDir = Path.Combine(scratch, "cache") });
        Assert.Equal(Path.Combine(scratch, "data"), switched.Data);
        Assert.Equal(Path.Combine(scratch, "cache"), switched.Cache);
    }

    [Fact]
    public void InstanceKeyFollowsTheDataFolder()
    {
        var a = DataPaths.Resolve(@"C:\Pkg\LocalState", @"C:\Pkg\LocalCache", new LaunchSwitches());
        var b = DataPaths.Resolve(@"C:\pkg\localstate", @"C:\Pkg\LocalCache", new LaunchSwitches());
        var c = DataPaths.Resolve(@"C:\Pkg\LocalState", @"C:\Pkg\LocalCache", new LaunchSwitches { DataDir = @"C:\scratch\data" });
        Assert.Equal(a.InstanceKey, b.InstanceKey);
        Assert.NotEqual(a.InstanceKey, c.InstanceKey);
        Assert.StartsWith("flash:", a.InstanceKey, StringComparison.Ordinal);
    }
}

// The log is process-wide and stops for good at shutdown, so this is the only test that starts it,
// alone in its collection, with nothing running beside it.
[CollectionDefinition(nameof(LogCollection), DisableParallelization = true)]
public sealed class LogCollection;

[Collection(nameof(LogCollection))]
public sealed class LogRoundTripTests
{
    [Fact]
    public void LogInitWriteAndShutdownRoundTrip()
    {
        using var scratch = new Scratch("log");
        var logs = Path.Combine(scratch.Path, "logs");
        Log.Initialize(logs, LogLevel.Info);
        using (var core = new Flash.Core.Core(new CoreConfig { DataDir = Path.Combine(scratch.Path, "data"), OnEvent = _ => { } }))
        {
            Log.Write(LogLevel.Info, "round trip line");
        }
        Log.Shutdown();
        var file = Assert.Single(Directory.GetFiles(logs, "flash.*.log"));
        var text = File.ReadAllText(file);
        Assert.Contains("round trip line", text, StringComparison.Ordinal);
        Assert.Contains("windows", text, StringComparison.Ordinal);
    }
}
