namespace Flash.Kit.HotKey;

/// <summary>One command hotkey's state.</summary>
/// <param name="ItemKey">The item the core binds it to.</param>
/// <param name="Wanted">The combo the core holds for it.</param>
/// <param name="Held">The combo registered now, or null.</param>
/// <param name="Outcome">The last registration's result.</param>
/// <param name="Error">Its Win32 error, 0 when none.</param>
/// <param name="Refusal">The rule that refused it, when refused.</param>
public sealed record CommandHotkeyState(string ItemKey, Combo? Wanted, Combo? Held, HotKeyOutcome Outcome, int Error, string? Refusal)
{
    /// <summary>The line the Commands page shows for the row, or null when it works.</summary>
    public string? StatusText => Outcome switch
    {
        HotKeyOutcome.Registered => null,
        HotKeyOutcome.Taken when Held is { } kept && kept != Wanted => $"Used by another app; Flash kept {kept.Display}",
        HotKeyOutcome.Taken => "Used by another app",
        HotKeyOutcome.Failed when Held is { } kept && kept != Wanted => $"could not be registered (error {Error}); Flash kept {kept.Display}",
        HotKeyOutcome.Failed => $"could not be registered (error {Error})",
        HotKeyOutcome.Unsupported => "not supported on Windows",
        HotKeyOutcome.Invalid => "not a shortcut",
        HotKeyOutcome.Refused => Refusal,
        _ => null,
    };
}

/// <summary>
/// The per-command hotkeys (UI thread, on the owner window). Each registration gets its own id, so
/// WM_HOTKEY names the combo by id; ids are never reused while unused ones remain. A changed combo that
/// fails keeps its previous one registered; a new one that fails registers nothing.
/// </summary>
public sealed class CommandHotKeys(Func<int, IHotkeyRegistrar> registrar, IKeyboardLayout layout, Func<Combo, string?>? refuse = null)
{
    /// <summary>The first id: the launcher keeps id 1.</summary>
    public const int FirstId = 2;
    /// <summary>The last id: the documented range ends at 0xBFFF, which the recorder's trial takes.</summary>
    public const int LastId = 0xBFFE;

    private readonly Dictionary<string, Entry> _byItem = new(StringComparer.Ordinal);
    private readonly Dictionary<int, Entry> _byId = [];
    private int _nextId = FirstId;
    private bool _paused;

    /// <summary>Every row's state, by item key.</summary>
    public IReadOnlyList<CommandHotkeyState> States => _byItem.Values.Select(e => e.State).ToList();

    /// <summary>How many command combos another app holds.</summary>
    public int TakenCount => _byItem.Values.Count(e => e.State.Outcome == HotKeyOutcome.Taken);

    /// <summary>The ids registered now.</summary>
    public IReadOnlyCollection<int> Ids => _byId.Keys;

    /// <summary>The state of one item, or null.</summary>
    public CommandHotkeyState? StateOf(string itemKey) => _byItem.GetValueOrDefault(itemKey)?.State;

    /// <summary>Applies the core's list as a diff: unchanged rows keep their registration.</summary>
    public void Apply(IReadOnlyList<(string Combo, string ItemKey)> hotkeys)
    {
        var wanted = hotkeys.ToDictionary(h => h.ItemKey, h => h.Combo, StringComparer.Ordinal);
        foreach (var gone in _byItem.Keys.Where(k => !wanted.ContainsKey(k)).ToList())
        {
            Unregister(_byItem[gone]);
            _ = _byItem.Remove(gone);
        }
        foreach (var (item, text) in wanted)
        {
            var combo = Combo.Parse(text);
            if (_byItem.TryGetValue(item, out var entry))
            {
                entry.CoreText = text;
                if (entry.State.Wanted == combo && (entry.State.Outcome == HotKeyOutcome.Registered || _paused))
                {
                    continue;
                }
                Change(entry, combo);
            }
            else
            {
                entry = new Entry(new CommandHotkeyState(item, combo, null, HotKeyOutcome.None, 0, null)) { CoreText = text };
                _byItem[item] = entry;
                Change(entry, combo);
            }
        }
    }

    /// <summary>
    /// The combo to fire for a WM_HOTKEY id, or null when the id is not one of these. A kept previous combo
    /// fires through the combo the core now holds for the item: the core no longer knows the kept one.
    /// </summary>
    public string? Dispatch(int id) => _byId.TryGetValue(id, out var entry) ? entry.CoreText : null;

    /// <summary>Unregisters every combo while the recorder listens.</summary>
    public void Pause()
    {
        if (_paused)
        {
            return;
        }
        _paused = true;
        foreach (var entry in _byItem.Values)
        {
            Unregister(entry);
        }
    }

    /// <summary>Registers every wanted combo again (after the recorder, a resume from sleep or a layout change).</summary>
    public void Resume()
    {
        _paused = false;
        ReRegisterAll();
    }

    /// <summary>Registers every row again from scratch: a combo on a layout-dependent key may now be another key.</summary>
    public void ReRegisterAll()
    {
        if (_paused)
        {
            return;
        }
        foreach (var entry in _byItem.Values)
        {
            var kept = entry.State.Held;
            Unregister(entry);
            entry.State = entry.State with { Held = null, Outcome = HotKeyOutcome.None };
            Change(entry, entry.State.Wanted, kept);
        }
    }

    /// <summary>Unregisters everything (quit).</summary>
    public void ReleaseAll()
    {
        foreach (var entry in _byItem.Values)
        {
            Unregister(entry);
        }
        _byItem.Clear();
    }

    private void Change(Entry entry, Combo? combo, Combo? previous = null)
    {
        previous ??= entry.State.Held;
        if (_paused)
        {
            entry.State = entry.State with { Wanted = combo };
            return;
        }
        Unregister(entry);
        var (outcome, error, refusal) = TryRegister(entry, combo);
        if (outcome == HotKeyOutcome.Registered)
        {
            entry.State = new CommandHotkeyState(entry.State.ItemKey, combo, combo, outcome, 0, null);
            return;
        }
        Combo? held = null;
        if (previous is not null && previous != combo && TryRegister(entry, previous).Outcome == HotKeyOutcome.Registered)
        {
            held = previous;
        }
        entry.State = new CommandHotkeyState(entry.State.ItemKey, combo, held, outcome, error, refusal);
    }

    private (HotKeyOutcome Outcome, int Error, string? Refusal) TryRegister(Entry entry, Combo? combo)
    {
        if (combo is null)
        {
            return (HotKeyOutcome.Invalid, 0, null);
        }
        if (refuse?.Invoke(combo) is { } refusal)
        {
            return (HotKeyOutcome.Refused, 0, refusal);
        }
        if (KeyCodes.Resolve(combo.Code, layout) is not { } vk)
        {
            return (HotKeyOutcome.Unsupported, 0, null);
        }
        var id = NextId();
        var r = registrar(id);
        var error = r.Register(combo.RegisterFlags, vk);
        if (error != 0)
        {
            return (error == HotKeyCenter.ErrorHotkeyAlreadyRegistered ? HotKeyOutcome.Taken : HotKeyOutcome.Failed, error, null);
        }
        entry.Id = id;
        entry.Registrar = r;
        _byId[id] = entry;
        return (HotKeyOutcome.Registered, 0, null);
    }

    private void Unregister(Entry entry)
    {
        if (entry.Registrar is { } r)
        {
            r.Unregister();
            _ = _byId.Remove(entry.Id);
            entry.Registrar = null;
            entry.Id = 0;
        }
    }

    private int NextId()
    {
        for (var tries = 0; tries <= LastId - FirstId; tries++)
        {
            var id = _nextId;
            _nextId = _nextId >= LastId ? FirstId : _nextId + 1;
            if (!_byId.ContainsKey(id))
            {
                return id;
            }
        }
        throw new InvalidOperationException("no hotkey id left");
    }

    private sealed class Entry(CommandHotkeyState state)
    {
        public CommandHotkeyState State { get; set; } = state;
        public string CoreText { get; set; } = "";
        public int Id { get; set; }
        public IHotkeyRegistrar? Registrar { get; set; }
    }
}
