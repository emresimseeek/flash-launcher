using Flash.Core;
using Flash.Kit.AI;
using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>The presets (AI Commands) with their routes, slugs, output modes and hotkeys, their file transfer,
/// the memories and the histories.</summary>
public sealed partial class AiPageModel
{
    private Dictionary<string, Combo> _hotkeys = new(StringComparer.Ordinal);
    private IReadOnlyList<string> _commandKeys = [];

    /// <summary>Every preset, built-in first, matching <paramref name="query"/> in its title, slug or prompt.</summary>
    public IReadOnlyList<AiCommand> Presets(string query = "")
    {
        var all = BuiltinCommands.Concat(CustomCommands);
        var needle = query.Trim();
        return needle.Length == 0
            ? all.ToList()
            : all.Where(c => c.Title.Contains(needle, StringComparison.OrdinalIgnoreCase)
                || c.Slug.Contains(needle.TrimStart('/'), StringComparison.OrdinalIgnoreCase)
                || c.Prompt.Contains(needle, StringComparison.OrdinalIgnoreCase)).ToList();
    }

    /// <summary>Whether a preset's hotkey may be changed here (the app passed its hotkey checks).</summary>
    public bool CanBindHotkeys => _services is not null;

    /// <summary>The launcher command whose hotkey opens the Selection AI palette.</summary>
    public const string SelectionPaletteCommand = "ai.selection_palette";

    /// <summary>The hotkey item of a preset as the core lists it, or null when the core has no such command.</summary>
    public string? PresetItemKey(string commandId) => CommandItemKey(AiValues.HotkeyCommand(commandId));

    /// <summary>The item key the core lists for the launcher command <paramref name="command"/> ("ai.quick_fix").</summary>
    public string? CommandItemKey(string command)
    {
        var suffix = ":" + command;
        return _commandKeys.FirstOrDefault(k => k.EndsWith(suffix, StringComparison.Ordinal));
    }

    /// <summary>A launcher command's hotkey, or null.</summary>
    public Combo? CommandHotkey(string command) => CommandItemKey(command) is { } key ? _hotkeys.GetValueOrDefault(key) : null;

    /// <summary>Binds a launcher command's hotkey; the red line, or null when it was set.</summary>
    public string? SetCommandHotkey(string command, Combo combo) => _services is null
        ? "Hotkeys can be set in Settings › Commands."
        : CommandItemKey(command) is { } key ? AssignHotkey(key, combo, _services) : "That command is not available.";

    /// <summary>Removes a launcher command's hotkey.</summary>
    public bool ClearCommandHotkey(string command) => CommandItemKey(command) is { } key && ClearHotkey(key);

    /// <summary>A preset's hotkey, or null.</summary>
    public Combo? PresetHotkey(string commandId) =>
        PresetItemKey(commandId) is { } key ? _hotkeys.GetValueOrDefault(key) : null;

    /// <summary>Binds a preset's hotkey; the red line, or null when it was set.</summary>
    public string? SetPresetHotkey(string commandId, Combo combo)
    {
        if (_services is null)
        {
            return "Hotkeys can be set in Settings › Commands.";
        }
        return PresetItemKey(commandId) is { } key
            ? AssignHotkey(key, combo, _services)
            : "Save the preset first; its command appears in a moment.";
    }

    /// <summary>Removes a preset's hotkey.</summary>
    public bool ClearPresetHotkey(string commandId) => PresetItemKey(commandId) is { } key && ClearHotkey(key);

    /// <summary>Saves a custom command (a new one when <paramref name="id"/> is empty or built in).</summary>
    public bool SaveCommand(string id, string title, string prompt, string provider = "", string model = "", string temperature = "",
        string slug = "", string outputMode = AiValues.OutputInline)
    {
        var typed = temperature.Trim();
        if ((typed.Length == 0 ? "" : AiValues.Temperature(typed)) is not { } temp)
        {
            SetError("commands", "A command's temperature is a number from 0 to 2, or empty for the default.");
            RaiseChanged();
            return false;
        }
        var cleanSlug = AiValues.Slug(slug);
        if (cleanSlug.Length > 0 && Presets().Any(c => c.Slug == cleanSlug && c.Id != id))
        {
            SetError("commands", $"/{cleanSlug} is already used by another preset.");
            RaiseChanged();
            return false;
        }
        var saved = _ai.SaveCommand(new AiCommand
        {
            Id = id.StartsWith("builtin.", StringComparison.Ordinal) ? "" : id,
            Title = title,
            Prompt = prompt,
            Provider = provider.Length == 0 ? "" : AiValues.ProviderId(provider),
            Model = provider.Length == 0 && model.Trim().Length == 0 ? "" : model,
            Temperature = temp,
            Slug = cleanSlug,
            OutputMode = AiValues.OutputMode(outputMode),
        });
        SetError("commands", saved is null ? LastLine : null);
        Reload();
        return saved is not null;
    }

    /// <summary>Deletes a custom command; a built-in one stays.</summary>
    public bool DeleteCommand(string id)
    {
        if (id.StartsWith("builtin.", StringComparison.Ordinal))
        {
            SetError("commands", "Built-in commands cannot be deleted.");
            RaiseChanged();
            return false;
        }
        var deleted = _ai.DeleteCommand(id);
        SetError("commands", deleted ? null : LastLine);
        Reload();
        return deleted;
    }

    /// <summary>The custom commands as a JSON document, or null when the core refused.</summary>
    public string? ExportCommands()
    {
        var json = _ai.ExportCommands();
        SetError("transfer", json is null ? LastLine : null);
        RaiseChanged();
        return json;
    }

    /// <summary>Imports an exported document; how many commands it took, or null when it was not one.</summary>
    public int? ImportCommands(string json)
    {
        var count = _ai.ImportCommands(json);
        SetError("transfer", count is null ? "That file is not a Flash AI commands export." : null);
        Reload();
        return count;
    }

    /// <summary>Saves a memory.</summary>
    public bool AddMemory(string content)
    {
        if (content.Trim().Length == 0)
        {
            return false;
        }
        var added = _ai.AddMemory(content) is not null;
        SetError("memories", added ? null : LastLine);
        Reload();
        return added;
    }

    /// <summary>The memories matching <paramref name="query"/>.</summary>
    public IReadOnlyList<AiMemory> MemoriesMatching(string query) =>
        query.Trim().Length == 0 ? Memories : Memories.Where(m => m.Content.Contains(query.Trim(), StringComparison.OrdinalIgnoreCase)).ToList();

    /// <summary>Deletes a memory.</summary>
    public bool DeleteMemory(string id)
    {
        var deleted = _ai.DeleteMemory(id);
        SetError("memories", deleted ? null : LastLine);
        Reload();
        return deleted;
    }

    /// <summary>Deletes every memory.</summary>
    public bool ClearMemories()
    {
        var cleared = _ai.ClearMemories();
        SetError("memories", cleared ? null : LastLine);
        Reload();
        return cleared;
    }

    /// <summary>Deletes the Quick AI history.</summary>
    public bool ClearQuickHistory()
    {
        var cleared = _ai.ClearQuickHistory();
        SetError("history", cleared ? null : LastLine);
        Reload();
        return cleared;
    }

    /// <summary>Deletes every chat, archived ones too; how many went.</summary>
    public int ClearChats()
    {
        var removed = _ai.Chats(includeArchived: true).Count(chat => _ai.DeleteChat(chat.Id));
        SetError("history", null);
        Reload();
        return removed;
    }

    private void ReloadHotkeys()
    {
        try
        {
            _commandKeys = Core.CommandList().Select(c => c.ItemKey).Where(k => k.Contains(":ai.", StringComparison.Ordinal)).ToList();
            var keys = _commandKeys.ToHashSet(StringComparer.Ordinal);
            _hotkeys = Core.Hotkeys()
                .Where(h => keys.Contains(h.ItemKey))
                .GroupBy(h => h.ItemKey, StringComparer.Ordinal)
                .Select(g => (g.Key, Combo: Combo.Parse(g.First().Combo)))
                .Where(h => h.Combo is not null)
                .ToDictionary(h => h.Key, h => h.Combo!, StringComparer.Ordinal);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"ai hotkeys not read kind={e.Kind}");
        }
    }
}
