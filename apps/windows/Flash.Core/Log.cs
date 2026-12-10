using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Log levels, with the same numbers as <c>FlashLogLevel</c>.</summary>
public enum LogLevel : uint
{
    /// <summary>Errors only.</summary>
    Error = 0,
    /// <summary>Warnings and errors.</summary>
    Warn = 1,
    /// <summary>Normal operation.</summary>
    Info = 2,
    /// <summary>Diagnostics.</summary>
    Debug = 3,
    /// <summary>Everything.</summary>
    Trace = 4,
}

/// <summary>
/// The process-wide log the core writes, shared by the app so both land in one timeline. It is
/// started once per process and stopped once, after the last core is freed.
/// </summary>
public static class Log
{
    /// <summary>Starts the log file in <paramref name="directory"/> (created if missing). Only the first call
    /// per process takes effect; later calls succeed and change nothing.</summary>
    public static void Initialize(string directory, LogLevel level)
    {
        ArgumentNullException.ThrowIfNull(directory);
        InitializeRaw(directory, (uint)level);
    }

    /// <summary>Writes one line as the Windows app. Never pass names, paths, queries or typed text.</summary>
    public static void Write(LogLevel level, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        WriteRaw((uint)level, (uint)FlashLogSource.WindowsApp, text);
    }

    /// <summary>Writes the queued lines and stops the log for the rest of the process. Call it last,
    /// after every core is disposed.</summary>
    public static void Shutdown() => NativeMethods.flash_log_shutdown();

    // Raw numbers so the bridge tests can pass values the enums cannot hold.
    internal static unsafe void InitializeRaw(string directory, uint level)
    {
        var bytes = Encoding.UTF8.GetBytes(directory);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* d = bytes)
        {
            status = NativeMethods.flash_log_init(d, (nuint)bytes.Length, level, &error);
        }
        FlashException.Check(status, error);
    }

    internal static unsafe void WriteRaw(uint level, uint source, string text)
    {
        var bytes = Encoding.UTF8.GetBytes(text);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* m = bytes)
        {
            status = NativeMethods.flash_log(level, source, m, (nuint)bytes.Length, &error);
        }
        FlashException.Check(status, error);
    }
}
