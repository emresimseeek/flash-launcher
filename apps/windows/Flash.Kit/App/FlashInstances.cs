using System.Diagnostics;
using Windows.Win32;

namespace Flash.Kit.App;

/// <summary>A process named Flash and the session it runs in; null when the session could not be read.</summary>
public sealed record FlashProcess(int Pid, uint? Session);

/// <summary>
/// Other Flash processes in this Windows session. A Flash on another data folder is a separate
/// instance with its own key, so it holds the launcher shortcut first and this one gets "taken"; the
/// user is then told that it is Flash itself, not another app. Another user's Flash never counts.
/// </summary>
public static class FlashInstances
{
    /// <summary>The text that replaces "used by another app" when the holder is another Flash.</summary>
    public const string AnotherFlashText = "Another Flash is already running with this shortcut.";

    /// <summary>How many of <paramref name="processes"/> run in <paramref name="session"/>, this process
    /// excluded; a process whose session could not be read is not counted.</summary>
    public static int OthersInSession(IEnumerable<FlashProcess> processes, int ownPid, uint session) =>
        processes.Count(p => p.Pid != ownPid && p.Session == session);

    /// <summary>The hotkey status line: <paramref name="takenText"/> unless another Flash in this session
    /// is the likely holder.</summary>
    public static string TakenStatus(string takenText, int othersInSession) => othersInSession > 0 ? AnotherFlashText : takenText;

    /// <summary>The processes named Flash on this PC with their sessions, read now.</summary>
    public static unsafe IReadOnlyList<FlashProcess> Read()
    {
        var found = new List<FlashProcess>();
        foreach (var process in Process.GetProcessesByName("Flash"))
        {
            using (process)
            {
                uint session;
                // Reading another user's process can fail; it then counts as not this session.
                found.Add(new(process.Id, PInvoke.ProcessIdToSessionId((uint)process.Id, &session) ? session : null));
            }
        }
        return found;
    }

    /// <summary>This process's session, or null when it cannot be read.</summary>
    public static unsafe uint? OwnSession()
    {
        uint session;
        return PInvoke.ProcessIdToSessionId((uint)Environment.ProcessId, &session) ? session : null;
    }
}
