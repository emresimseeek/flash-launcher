using System.Globalization;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.QuickLook;

/// <summary>Shows and closes the preview window; the app draws it, the tests record.</summary>
public interface IQuickLookPresenter
{
    /// <summary>Shows <paramref name="path"/> without taking the focus from File Explorer.</summary>
    void Show(string path);

    /// <summary>Closes the preview.</summary>
    void Close();
}

/// <summary>Where the Space Quick Look switch is saved.</summary>
public interface ISpaceQuickLookStore
{
    /// <summary>The saved switch; on when nothing is saved or the file is unreadable.</summary>
    bool LoadEnabled();

    /// <summary>Saves the switch; a failed write keeps it for this run only.</summary>
    void SaveEnabled(bool enabled);
}

/// <summary>The switch kept in memory (tests and the memory-store switch).</summary>
public sealed class InMemorySpaceQuickLookStore(bool enabled = true) : ISpaceQuickLookStore
{
    /// <summary>The value last saved.</summary>
    public bool Enabled { get; private set; } = enabled;

    /// <inheritdoc />
    public bool LoadEnabled() => Enabled;

    /// <inheritdoc />
    public void SaveEnabled(bool enabled) => Enabled = enabled;
}

/// <summary>The switch as a small JSON file in the data folder, written with the writer (no reflection).</summary>
public sealed class FileSpaceQuickLookStore(string path) : ISpaceQuickLookStore
{
    /// <inheritdoc />
    public bool LoadEnabled()
    {
        try
        {
            if (!File.Exists(path))
            {
                return true;
            }
            using var doc = JsonDocument.Parse(File.ReadAllBytes(path));
            return doc.RootElement.ValueKind != JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("enabled", out var on)
                || on.ValueKind != JsonValueKind.False;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return true;
        }
    }

    /// <inheritdoc />
    public void SaveEnabled(bool enabled)
    {
        var temp = path + ".tmp";
        try
        {
            if (Path.GetDirectoryName(path) is { Length: > 0 } dir)
            {
                _ = Directory.CreateDirectory(dir);
            }
            using (var stream = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartObject();
                writer.WriteBoolean("enabled", enabled);
                writer.WriteEndObject();
            }
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"space quick look setting not saved type={e.GetType().Name}");
        }
    }
}

/// <summary>
/// Space Quick Look's state: whether it is on, whether a preview is open and for which item. The hook's
/// decisions arrive here with the selection File Explorer reported; a Game Mode Guard switch or turning the
/// feature off closes an open preview. Paths are never logged.
/// </summary>
public sealed class SpaceQuickLookSession(IQuickLookPresenter presenter, ISpaceQuickLookStore store)
{
    /// <summary>Whether Space in File Explorer opens a preview.</summary>
    public bool IsEnabled { get; private set; } = store.LoadEnabled();

    /// <summary>Whether a preview is open.</summary>
    public bool IsOpen { get; private set; }

    /// <summary>The item the preview shows, or null.</summary>
    public string? CurrentPath { get; private set; }

    /// <summary>Raised after <see cref="IsEnabled"/> or <see cref="IsOpen"/> changes.</summary>
    public event Action? Changed;

    /// <summary>The status line for the switch.</summary>
    public static string StatusLine(bool enabled) => enabled ? "Space Quick Look on" : "Space Quick Look off";

    /// <summary>Opens the preview for <paramref name="path"/>; nothing selected (null) keeps it closed.</summary>
    public bool Open(string? path)
    {
        if (!IsEnabled || string.IsNullOrEmpty(path))
        {
            return false;
        }
        CurrentPath = path;
        IsOpen = true;
        presenter.Show(path);
        Changed?.Invoke();
        return true;
    }

    /// <summary>Shows the new selection after an arrow key; the same item or no selection changes nothing.</summary>
    public bool Follow(string? path)
    {
        if (!IsOpen || string.IsNullOrEmpty(path) || string.Equals(path, CurrentPath, StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }
        CurrentPath = path;
        presenter.Show(path);
        return true;
    }

    /// <summary>Closes the preview if it is open.</summary>
    public void Close()
    {
        if (!IsOpen)
        {
            return;
        }
        IsOpen = false;
        CurrentPath = null;
        presenter.Close();
        Changed?.Invoke();
    }

    /// <summary>The user closed the window itself (its close button, Esc while it had the focus).</summary>
    public void PresenterClosed()
    {
        if (!IsOpen)
        {
            return;
        }
        IsOpen = false;
        CurrentPath = null;
        Changed?.Invoke();
    }

    /// <summary>Turns the feature on or off and saves it; off closes an open preview.</summary>
    public void SetEnabled(bool enabled)
    {
        if (enabled == IsEnabled)
        {
            return;
        }
        IsEnabled = enabled;
        store.SaveEnabled(enabled);
        if (!enabled)
        {
            Close();
        }
        Changed?.Invoke();
    }

    /// <summary>Flips the switch and returns the status line.</summary>
    public string Toggle()
    {
        SetEnabled(!IsEnabled);
        return StatusLine(IsEnabled);
    }

    /// <summary>A fullscreen game took the foreground: the preview must not stay over it.</summary>
    public void GameModeChanged(bool active)
    {
        if (active)
        {
            Close();
        }
    }

    /// <summary>A log line with the state only.</summary>
    public string LogLine() => string.Create(CultureInfo.InvariantCulture,
        $"space_quick_look enabled={IsEnabled} open={IsOpen}");
}
