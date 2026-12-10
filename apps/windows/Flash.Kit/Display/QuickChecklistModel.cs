using System.Text;
using System.Text.Json;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>One immutable checklist task item.</summary>
/// <param name="Id">Stable unique item identifier.</param>
/// <param name="Text">Trimmed task text (at most 160 characters).</param>
/// <param name="IsDone">True when the task is completed.</param>
/// <param name="CreatedUtc">UTC creation timestamp.</param>
public sealed record QuickChecklistItem(string Id, string Text, bool IsDone, DateTimeOffset CreatedUtc);

/// <summary>Integer screen bounds in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct QuickChecklistBounds(int X, int Y, int Width, int Height);

/// <summary>Limits and HUD geometry constants for the Floating Quick Checklist.</summary>
public static class QuickChecklistMetrics
{
    /// <summary>Maximum number of items allowed in the checklist.</summary>
    public const int MaxItems = 32;

    /// <summary>Maximum character length of a single checklist item.</summary>
    public const int MaxTextLength = 160;

    /// <summary>Default HUD window width in DIPs.</summary>
    public const double WindowWidthDip = 400.0;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const double WindowHeightDip = 440.0;

    /// <summary>Screen edge margin in DIPs.</summary>
    public const double MarginDip = 16.0;
}

/// <summary>Persistence abstraction for the Quick Checklist (NativeAOT reflection-free).</summary>
public interface IQuickChecklistStore
{
    /// <summary>Loads persisted items (returning an empty list if none exist or file is corrupt).</summary>
    IReadOnlyList<QuickChecklistItem> Load();

    /// <summary>Persists the full ordered item list.</summary>
    void Save(IReadOnlyList<QuickChecklistItem> items);
}

/// <summary>In-memory store used for headless unit tests and memory-store test runs.</summary>
public sealed class InMemoryQuickChecklistStore : IQuickChecklistStore
{
    private List<QuickChecklistItem> _items = [];

    /// <summary>Number of save operations performed.</summary>
    public int SaveCount { get; private set; }

    /// <inheritdoc />
    public IReadOnlyList<QuickChecklistItem> Load() => _items.ToArray();

    /// <inheritdoc />
    public void Save(IReadOnlyList<QuickChecklistItem> items)
    {
        _items = [.. items];
        SaveCount++;
    }
}

/// <summary>
/// NativeAOT reflection-free atomic JSON file store for Quick Checklist items.
/// Writes via temp file + atomic move and preserves corrupt files with a <c>.corrupt</c> backup.
/// </summary>
public sealed class FileQuickChecklistStore : IQuickChecklistStore
{
    private readonly string _filePath;

    /// <summary>Creates a file store backed by <paramref name="filePath"/>.</summary>
    public FileQuickChecklistStore(string filePath)
    {
        _filePath = filePath;
    }

    /// <summary>True when the most recent <see cref="Load"/> detected and preserved a corrupt JSON file.</summary>
    public bool CorruptRecovered { get; private set; }

    /// <summary>True when the most recent <see cref="Load"/> hit a transient I/O or access error.</summary>
    public bool LastLoadHadTransientError { get; private set; }

    /// <inheritdoc />
    public IReadOnlyList<QuickChecklistItem> Load()
    {
        CorruptRecovered = false;
        LastLoadHadTransientError = false;
        if (!File.Exists(_filePath))
        {
            return [];
        }

        try
        {
            var bytes = File.ReadAllBytes(_filePath);
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
            {
                PreserveCorruptFile();
                return [];
            }

            var list = new List<QuickChecklistItem>();
            foreach (var elem in doc.RootElement.EnumerateArray())
            {
                if (list.Count >= QuickChecklistMetrics.MaxItems)
                {
                    break;
                }
                if (elem.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                var id = elem.TryGetProperty("id", out var idProp) && idProp.ValueKind == JsonValueKind.String
                    ? idProp.GetString() ?? ""
                    : "";
                var text = elem.TryGetProperty("text", out var textProp) && textProp.ValueKind == JsonValueKind.String
                    ? QuickChecklistModel.NormalizeText(textProp.GetString())
                    : "";
                if (string.IsNullOrEmpty(text))
                {
                    continue;
                }
                if (string.IsNullOrEmpty(id))
                {
                    id = Guid.NewGuid().ToString("N");
                }
                var done = elem.TryGetProperty("isDone", out var doneProp) && doneProp.ValueKind == JsonValueKind.True;
                var created = elem.TryGetProperty("createdUtc", out var createdProp)
                    && createdProp.ValueKind == JsonValueKind.String
                    && DateTimeOffset.TryParse(createdProp.GetString(), out var parsedTime)
                        ? parsedTime.ToUniversalTime()
                        : DateTimeOffset.UtcNow;

                list.Add(new QuickChecklistItem(id, text, done, created));
            }
            return list;
        }
        catch (JsonException)
        {
            PreserveCorruptFile();
            return [];
        }
        catch (IOException)
        {
            LastLoadHadTransientError = true;
            return [];
        }
        catch (UnauthorizedAccessException)
        {
            LastLoadHadTransientError = true;
            return [];
        }
    }

    /// <inheritdoc />
    public void Save(IReadOnlyList<QuickChecklistItem> items)
    {
        if (LastLoadHadTransientError && File.Exists(_filePath))
        {
            return;
        }
        var dir = Path.GetDirectoryName(_filePath);
        if (!string.IsNullOrEmpty(dir))
        {
            Directory.CreateDirectory(dir);
        }

        var tmpPath = $"{_filePath}.tmp.{Guid.NewGuid():N}";
        try
        {
            using (var stream = new FileStream(tmpPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartArray();
                foreach (var item in items)
                {
                    writer.WriteStartObject();
                    writer.WriteString("id", item.Id);
                    writer.WriteString("text", item.Text);
                    writer.WriteBoolean("isDone", item.IsDone);
                    writer.WriteString("createdUtc", item.CreatedUtc.ToUniversalTime().ToString("O"));
                    writer.WriteEndObject();
                }
                writer.WriteEndArray();
                writer.Flush();
            }
            File.Move(tmpPath, _filePath, overwrite: true);
        }
        finally
        {
            if (File.Exists(tmpPath))
            {
                try
                {
                    File.Delete(tmpPath);
                }
                catch (IOException)
                {
                }
            }
        }
    }

    private void PreserveCorruptFile()
    {
        CorruptRecovered = true;
        var backupPath = $"{_filePath}.corrupt";
        try
        {
            if (!File.Exists(backupPath))
            {
                File.Move(_filePath, backupPath, overwrite: false);
            }
        }
        catch (IOException)
        {
        }
    }
}

/// <summary>Actions exposed in the Flash Actions Panel for the Quick Checklist.</summary>
public enum QuickChecklistActionKind
{
    /// <summary>Show or hide the Floating Quick Checklist HUD.</summary>
    ToggleHud = 0,

    /// <summary>Copy all checklist items as GitHub Flavored Markdown checkboxes.</summary>
    CopyMarkdown = 1,

    /// <summary>Remove all completed checklist items.</summary>
    ClearCompleted = 2,
}

/// <summary>Row actions and shortcut definitions for the Floating Quick Checklist HUD.</summary>
public static class QuickChecklistAction
{
    private const string ToggleIcon = "flash.quick_checklist.toggle";
    private const string CopyMdIcon = "flash.quick_checklist.copy_md";
    private const string ClearDoneIcon = "flash.quick_checklist.clear_done";

    /// <summary>Creates the synthetic actions-panel entries for Quick Checklist.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('Q', Primary: true, Shift: false, Alt: true),
                Title: "Quick Checklist",
                Footer: "Checklist",
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Quick Checklist: Copy Markdown",
                Footer: "Copy MD",
                NamesFrontApp: false,
                Icon: CopyMdIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Quick Checklist: Clear Completed",
                Footer: "Clear Done",
                NamesFrontApp: false,
                Icon: ClearDoneIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="QuickChecklistActionKind"/>.</summary>
    public static QuickChecklistActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon => QuickChecklistActionKind.ToggleHud,
            CopyMdIcon => QuickChecklistActionKind.CopyMarkdown,
            ClearDoneIcon => QuickChecklistActionKind.ClearCompleted,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Quick Checklist tests and the WinUI 3 HUD controller.</summary>
public interface IQuickChecklistDriver
{
    /// <summary>Shows the floating checklist HUD.</summary>
    void ShowHud();

    /// <summary>Refreshes the checklist HUD content and progress bar.</summary>
    void UpdateHud();

    /// <summary>Hides the floating checklist HUD.</summary>
    void HideHud();
}

/// <summary>
/// Pure headless model for the Floating Always-on-Top Quick Checklist HUD.
/// Enforces 32-item and 160-character limits, supports CRUD, reordering, Markdown export,
/// atomic JSON persistence, and strictly privacy-safe count-only logging.
/// </summary>
public sealed class QuickChecklistModel
{
    private readonly IQuickChecklistStore _store;
    private readonly List<QuickChecklistItem> _items;

    /// <summary>Creates a checklist model loaded from <paramref name="store"/>.</summary>
    public QuickChecklistModel(IQuickChecklistStore store)
    {
        _store = store;
        _items = [.. store.Load().Take(QuickChecklistMetrics.MaxItems)];
    }

    /// <summary>Ordered checklist items.</summary>
    public IReadOnlyList<QuickChecklistItem> Items => _items;

    /// <summary>Total number of items in the checklist.</summary>
    public int TotalCount => _items.Count;

    /// <summary>Number of completed items in the checklist.</summary>
    public int CompletedCount => _items.Count(i => i.IsDone);

    /// <summary>Normalized completion fraction (<c>0.0..1.0</c>).</summary>
    public double ProgressFraction =>
        _items.Count == 0 ? 0.0 : (double)CompletedCount / _items.Count;

    /// <summary>True while the checklist HUD is visible.</summary>
    public bool IsShown { get; private set; }

    /// <summary>Non-PII error message when the most recent persistence write failed, if any.</summary>
    public string? LastSaveError { get; private set; }

    /// <summary>Trims whitespace, flattens line breaks, and caps text to 160 characters.</summary>
    public static string NormalizeText(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw))
        {
            return "";
        }
        var flat = raw.Replace('\r', ' ').Replace('\n', ' ').Replace('\t', ' ').Trim();
        return flat.Length <= QuickChecklistMetrics.MaxTextLength
            ? flat
            : flat[..QuickChecklistMetrics.MaxTextLength].TrimEnd();
    }

    /// <summary>Formats the header line (e.g. <c>"Checklist · 2/5"</c>).</summary>
    public string FormatHeader() => $"Checklist \u00B7 {CompletedCount}/{TotalCount}";

    /// <summary>Formats a privacy-safe diagnostic log line containing counts only (never task text).</summary>
    public string FormatLogLine() =>
        $"quick_checklist shown={(IsShown ? 1 : 0)} total={TotalCount} done={CompletedCount}";

    /// <summary>Adds a new task item if text is non-empty and count is below 32.</summary>
    public QuickChecklistItem? Add(string? rawText, IQuickChecklistDriver? driver = null, DateTimeOffset? nowUtc = null)
    {
        if (_items.Count >= QuickChecklistMetrics.MaxItems)
        {
            return null;
        }
        var text = NormalizeText(rawText);
        if (text.Length == 0)
        {
            return null;
        }
        var item = new QuickChecklistItem(
            Id: Guid.NewGuid().ToString("N"),
            Text: text,
            IsDone: false,
            CreatedUtc: (nowUtc ?? DateTimeOffset.UtcNow).ToUniversalTime());
        _items.Add(item);
        Persist(driver);
        return item;
    }

    /// <summary>Toggles completion state of the item with <paramref name="id"/>.</summary>
    public bool Toggle(string id, IQuickChecklistDriver? driver = null)
    {
        var idx = _items.FindIndex(i => string.Equals(i.Id, id, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        var current = _items[idx];
        _items[idx] = current with { IsDone = !current.IsDone };
        Persist(driver);
        return true;
    }

    /// <summary>Removes the item with <paramref name="id"/>.</summary>
    public bool Remove(string id, IQuickChecklistDriver? driver = null)
    {
        var idx = _items.FindIndex(i => string.Equals(i.Id, id, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        _items.RemoveAt(idx);
        Persist(driver);
        return true;
    }

    /// <summary>Moves the item with <paramref name="id"/> one position toward the top.</summary>
    public bool MoveUp(string id, IQuickChecklistDriver? driver = null)
    {
        var idx = _items.FindIndex(i => string.Equals(i.Id, id, StringComparison.Ordinal));
        if (idx <= 0)
        {
            return false;
        }
        (_items[idx - 1], _items[idx]) = (_items[idx], _items[idx - 1]);
        Persist(driver);
        return true;
    }

    /// <summary>Moves the item with <paramref name="id"/> one position toward the bottom.</summary>
    public bool MoveDown(string id, IQuickChecklistDriver? driver = null)
    {
        var idx = _items.FindIndex(i => string.Equals(i.Id, id, StringComparison.Ordinal));
        if (idx < 0 || idx + 1 >= _items.Count)
        {
            return false;
        }
        (_items[idx + 1], _items[idx]) = (_items[idx], _items[idx + 1]);
        Persist(driver);
        return true;
    }

    /// <summary>Removes all completed items and returns how many were removed.</summary>
    public int ClearCompleted(IQuickChecklistDriver? driver = null)
    {
        var removed = _items.RemoveAll(i => i.IsDone);
        if (removed > 0)
        {
            Persist(driver);
        }
        return removed;
    }

    /// <summary>Removes all items from the checklist.</summary>
    public void ClearAll(IQuickChecklistDriver? driver = null)
    {
        if (_items.Count == 0)
        {
            return;
        }
        _items.Clear();
        Persist(driver);
    }

    /// <summary>Exports all checklist items as GitHub Flavored Markdown checkboxes.</summary>
    public string ExportMarkdown()
    {
        if (_items.Count == 0)
        {
            return "";
        }
        var sb = new StringBuilder();
        foreach (var item in _items)
        {
            sb.Append(item.IsDone ? "- [x] " : "- [ ] ").AppendLine(item.Text);
        }
        return sb.ToString().TrimEnd();
    }

    /// <summary>Toggles HUD visibility.</summary>
    public bool ToggleHud(IQuickChecklistDriver driver)
    {
        if (IsShown)
        {
            IsShown = false;
            driver.HideHud();
            return false;
        }
        IsShown = true;
        driver.ShowHud();
        return true;
    }

    /// <summary>Hides the HUD and marks it not shown.</summary>
    public void Hide(IQuickChecklistDriver driver)
    {
        IsShown = false;
        driver.HideHud();
    }

    /// <summary>Forces teardown during application shutdown.</summary>
    public void Shutdown(IQuickChecklistDriver? driver)
    {
        IsShown = false;
        driver?.HideHud();
    }

    /// <summary>Computes top-right HUD window bounds inside <paramref name="workArea"/>.</summary>
    public static QuickChecklistBounds TopRightBounds(QuickChecklistBounds workArea, double scale)
    {
        var safeScale = scale > 0.0 && !double.IsNaN(scale) && !double.IsInfinity(scale) ? scale : 1.0;
        var margin = (int)Math.Round(QuickChecklistMetrics.MarginDip * safeScale);
        var w = Math.Min((int)Math.Round(QuickChecklistMetrics.WindowWidthDip * safeScale), Math.Max(300, workArea.Width - (margin * 2)));
        var h = Math.Min((int)Math.Round(QuickChecklistMetrics.WindowHeightDip * safeScale), Math.Max(280, workArea.Height - (margin * 2)));
        var x = workArea.X + workArea.Width - w - margin;
        var y = workArea.Y + margin;
        return new QuickChecklistBounds(x, y, w, h);
    }

    private void Persist(IQuickChecklistDriver? driver)
    {
        try
        {
            _store.Save(_items);
            LastSaveError = null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            LastSaveError = "Could not save checklist changes";
        }
        driver?.UpdateHud();
    }
}
