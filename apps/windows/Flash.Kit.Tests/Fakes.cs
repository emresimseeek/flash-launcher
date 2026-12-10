using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Shell;

namespace Flash.Kit.Tests;

/// <summary>A folder under the test output, removed when the test ends.</summary>
internal sealed class Scratch : IDisposable
{
    public Scratch(string name)
    {
        Path = System.IO.Path.Combine(AppContext.BaseDirectory, "test-tmp", $"{name}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(Path);
    }

    public string Path { get; }

    public void Dispose()
    {
        try
        {
            Directory.Delete(Path, recursive: true);
        }
        catch (IOException)
        {
            // A file the core still holds; the next run's folder has another name.
        }
    }
}

/// <summary>Records every call and answers with scripted Win32 errors.</summary>
internal sealed class FakeRegistrar : IHotkeyRegistrar
{
    public List<string> Calls { get; } = [];

    /// <summary>The error each next Register returns (0 when the queue is empty).</summary>
    public Queue<int> Errors { get; } = new();

    public int Register(HotKeyModifiers flags, uint virtualKey)
    {
        Calls.Add($"register {(uint)flags:X} {virtualKey:X}");
        return Errors.Count > 0 ? Errors.Dequeue() : 0;
    }

    public void Unregister() => Calls.Add("unregister");
}

/// <summary>US layout scan codes for the keys the tests use.</summary>
internal sealed class FakeLayout : IKeyboardLayout
{
    public Dictionary<uint, uint> Map { get; } = new() { [0x1E] = 0x41, [0x2D] = 0x58, [0x0B] = 0x30 };

    public uint VirtualKeyForScanCode(uint scanCode) => Map.TryGetValue(scanCode, out var vk) ? vk : 0;
}

/// <summary>Records what the controller asks of the window.</summary>
internal sealed class FakePanel : IPanelHost
{
    public List<string> Calls { get; } = [];

    public void ShowPanel(ShowSource source) => Calls.Add($"show {source}");

    public void HidePanel(HideReason reason) => Calls.Add($"hide {reason}");

    public void ResetContent() => Calls.Add("reset");
}

/// <summary>Records the notification-area calls.</summary>
internal sealed class FakeTray : ITrayShell
{
    public List<string> Calls { get; } = [];

    public int AddResult { get; set; }

    public void LoadGlyph(TrayGlyph glyph) => Calls.Add($"load {glyph}");

    public int Add()
    {
        Calls.Add("add");
        return AddResult;
    }

    public int SetVersion()
    {
        Calls.Add("version");
        return 0;
    }

    public int UpdateGlyph()
    {
        Calls.Add("modify");
        return 0;
    }

    public int Delete()
    {
        Calls.Add("delete");
        return 0;
    }
}
