using Flash.Kit.Support;

namespace Flash.Kit.Actions;

/// <summary>Writes the command's name to the timing file and performs nothing, so no test run can lock,
/// sleep, sign out, restart or shut down the machine it runs on.</summary>
public sealed class RecordingRunner(Action<string> timingLine) : ISystemCommandRunner
{
    /// <inheritdoc />
    public void Run(string name, Action<string?> done)
    {
        timingLine($"system {name}");
        done(null);
    }
}

/// <summary>Which runner a process gets.</summary>
public static class SystemRunners
{
    /// <summary>The recording runner whenever a timing file is present, whatever the other switches say;
    /// the live runner is never even built then, so dropping a switch from a test launch cannot reach it.</summary>
    public static ISystemCommandRunner Choose(LaunchSwitches switches, Action<string> timingLine, Func<ISystemCommandRunner> live) =>
        switches.IsTestLaunch ? new RecordingRunner(timingLine) : live();
}
