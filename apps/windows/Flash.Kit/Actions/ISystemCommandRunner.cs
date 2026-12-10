namespace Flash.Kit.Actions;

/// <summary>Runs one of the core's system commands by the name it returns.</summary>
public interface ISystemCommandRunner
{
    /// <summary>Starts the command; <paramref name="done"/> runs later on the UI thread with the failure
    /// line, or null when the command was started (or does not report failures).</summary>
    void Run(string name, Action<string?> done);
}
