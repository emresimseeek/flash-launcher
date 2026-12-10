using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>How a core-managed program run ended; same numbers as <c>FlashProgramOutcome</c>.</summary>
public enum ProgramOutcome : uint
{
    /// <summary>Exited normally; ExitCode holds the status code.</summary>
    Exited = 0,
    /// <summary>Ended on Unix by a signal Flash did not send.</summary>
    Signalled = 1,
    /// <summary>Killed at its deadline with its process group or job.</summary>
    TimedOut = 2,
    /// <summary>The program could not be started.</summary>
    NotStarted = 3,
    /// <summary>The concurrent program limit was reached; nothing started.</summary>
    Busy = 4,
    /// <summary>This row already has a live run; nothing started.</summary>
    AlreadyRunning = 5,
    /// <summary>Stopped by CancelProgram or leaving the output scope.</summary>
    Cancelled = 6,
    /// <summary>Stopped because captured output reached the byte cap.</summary>
    OutputCapped = 7,
}

/// <summary>A core-managed program run ended.</summary>
public sealed record ProgramDoneEvent(ProgramOutcome Outcome, ulong RunId, uint Plugin, int ExitCode, string Message = "") : FlashEvent;

public sealed partial class Core
{
    /// <summary>Starts or coalesces an Apple Shortcuts catalog refresh (macOS only).</summary>
    public unsafe void RefreshAppleShortcuts()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_apple_shortcuts_refresh(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Starts the core-managed program for <paramref name="itemKey"/> and returns its run id.</summary>
    public unsafe ulong RunProgram(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var bytes = Encoding.UTF8.GetBytes(itemKey);
        ulong runId = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_program_run(lease.Raw, ptr, (nuint)bytes.Length, &runId, &error);
        }
        FlashException.Check(status, error);
        return runId;
    }

    /// <summary>Stops a live core-managed program run for <paramref name="itemKey"/>, if one is running.</summary>
    public unsafe void CancelProgram(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var bytes = Encoding.UTF8.GetBytes(itemKey);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_program_cancel(lease.Raw, ptr, (nuint)bytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Reports which <see cref="SearchScope"/> the panel now shows.</summary>
    public unsafe void ScopeShown(SearchScope scope)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_scope_shown(lease.Raw, (uint)scope, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Deletes every stored shell command history row, keeping the setting unchanged.</summary>
    public unsafe void ClearShellHistory()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_shell_history_clear(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Returns the <see cref="FlashActionKind.OpenTerminal"/> action opening absolute <paramref name="folder"/>
    /// in a new window of the preferred installed terminal.</summary>
    public unsafe FlashAction TerminalOpenAction(string folder)
    {
        ArgumentNullException.ThrowIfNull(folder);
        var bytes = Encoding.UTF8.GetBytes(folder);
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            var str = new FlashStr { ptr = ptr, len = (nuint)bytes.Length };
            using var lease = Acquire();
            status = NativeMethods.flash_terminal_open_action(lease.Raw, str, &action, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }
}
