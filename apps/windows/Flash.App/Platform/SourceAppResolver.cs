using Flash.Kit.Clipboard;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Threading;

namespace Flash.App.Platform;

/// <summary>The process facts of a copy's source, read on the clipboard thread when the update arrives.</summary>
internal sealed unsafe class SourceAppResolver : IProcessLookup
{
    // Package identity strings stay well below this (the identity limits), and so do Win32 paths here.
    private const int NameLimit = 1024;

    public uint OwnerProcess()
    {
        var owner = PInvoke.GetClipboardOwner();
        return owner.IsNull ? 0 : ProcessOf(owner);
    }

    public uint ForegroundProcess()
    {
        var front = PInvoke.GetForegroundWindow();
        return front.IsNull ? 0 : ProcessOf(front);
    }

    public string? Aumid(uint process) => WithProcess(process, handle =>
    {
        var buffer = stackalloc char[NameLimit];
        uint length = NameLimit;
        var result = PInvoke.GetApplicationUserModelId(handle, &length, buffer);
        return result == WIN32_ERROR.ERROR_SUCCESS && length > 1 ? new string(buffer, 0, (int)length - 1) : null;
    });

    public string? ExeName(uint process) => ExePath(process) is { } path ? Path.GetFileName(path) : null;

    /// <summary>The full path of the process's executable, or null.</summary>
    public string? ExePath(uint process) => WithProcess(process, handle =>
    {
        var buffer = stackalloc char[NameLimit];
        uint length = NameLimit;
        if (!PInvoke.QueryFullProcessImageName(handle, PROCESS_NAME_FORMAT.PROCESS_NAME_WIN32, buffer, &length))
        {
            return null;
        }
        return new string(buffer, 0, (int)length);
    });

    private static uint ProcessOf(HWND window)
    {
        uint process = 0;
        _ = PInvoke.GetWindowThreadProcessId(window, &process);
        return process;
    }

    private static string? WithProcess(uint process, Func<HANDLE, string?> read)
    {
        if (process == 0)
        {
            return null;
        }
        var handle = PInvoke.OpenProcess(PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION, false, process);
        if (handle.IsNull)
        {
            return null;
        }
        try
        {
            return read(handle);
        }
        finally
        {
            _ = PInvoke.CloseHandle(handle);
        }
    }
}
