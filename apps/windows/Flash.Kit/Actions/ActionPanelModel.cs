using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Actions;

/// <summary>What a key did in the open panel.</summary>
public enum PanelKey
{
    /// <summary>Not the panel's key; the launcher handles it.</summary>
    NotHandled,
    /// <summary>Handled inside the panel (a move, or nothing to do).</summary>
    Handled,
    /// <summary>The panel closes; the launcher stays.</summary>
    Close,
    /// <summary>The selected item runs (after the panel hides).</summary>
    Run,
}

/// <summary>
/// The actions panel's state (UI thread): the selected row's entries as the core lists them, the filter
/// typed into it, and the selection. Text reaches the filter as characters the field received, never as
/// key codes, so shifted, AltGr, dead-key and IME text all arrive as typed.
/// </summary>
public sealed class ActionPanelModel
{
    private IReadOnlyList<PanelAction> _all = [];

    /// <summary>Whether the panel is open.</summary>
    public bool IsOpen { get; private set; }

    /// <summary>The header: the selected row's title.</summary>
    public string Header { get; private set; } = "";

    /// <summary>The filter text.</summary>
    public string Filter { get; private set; } = "";

    /// <summary>The items the filter keeps.</summary>
    public IReadOnlyList<PanelAction> Items { get; private set; } = [];

    /// <summary>The selected item's index in <see cref="Items"/>, -1 when none.</summary>
    public int Selected { get; private set; } = -1;

    /// <summary>The selected item, or null.</summary>
    public PanelAction? SelectedItem => Selected >= 0 && Selected < Items.Count ? Items[Selected] : null;

    /// <summary>Opens for a row with its action list; false (nothing opens) without a row or a list.
    /// <paramref name="frontApp"/> is the app in front when the launcher showed, or null.</summary>
    public bool Open(string? rowTitle, IReadOnlyList<RowAction>? actions, string? frontApp)
    {
        if (rowTitle is null || actions is not { Count: > 0 })
        {
            return false;
        }
        Header = rowTitle;
        _all = actions.Select(a => PanelAction.From(a, frontApp)).ToList();
        Filter = "";
        IsOpen = true;
        Apply();
        return true;
    }

    /// <summary>Closes the panel (Esc, Ctrl+K again, the launcher hiding, an item running).</summary>
    public void Close()
    {
        IsOpen = false;
        Filter = "";
        Items = [];
        Selected = -1;
    }

    /// <summary>Characters the launcher's field received while the panel is open.</summary>
    public void Type(string characters)
    {
        if (!IsOpen || characters.Length == 0)
        {
            return;
        }
        Filter += characters;
        Apply();
    }

    /// <summary>Backspace: removes the last character; nothing on an empty filter.</summary>
    public void Backspace()
    {
        if (!IsOpen || Filter.Length == 0)
        {
            return;
        }
        var info = new StringInfo(Filter);
        Filter = info.LengthInTextElements <= 1 ? "" : info.SubstringByTextElements(0, info.LengthInTextElements - 1);
        Apply();
    }

    /// <summary>Clears the filter.</summary>
    public void ClearFilter()
    {
        Filter = "";
        Apply();
    }

    /// <summary>Moves the selection by one, clamped.</summary>
    public void Move(int delta)
    {
        if (Items.Count == 0)
        {
            return;
        }
        Selected = Math.Clamp(Selected + delta, 0, Items.Count - 1);
    }

    /// <summary>Selects an item by index (a pointer over it or a click).</summary>
    public void Select(int index)
    {
        if (index >= 0 && index < Items.Count)
        {
            Selected = index;
        }
    }

    /// <summary>A key in the open panel: Up/Down move, Enter runs, Esc closes; Ctrl+K is the launcher's toggle.</summary>
    public PanelKey Key(PanelKeyName key)
    {
        if (!IsOpen)
        {
            return PanelKey.NotHandled;
        }
        switch (key)
        {
            case PanelKeyName.Up:
                Move(-1);
                return PanelKey.Handled;
            case PanelKeyName.Down:
                Move(1);
                return PanelKey.Handled;
            case PanelKeyName.Enter:
                return SelectedItem is null ? PanelKey.Handled : PanelKey.Run;
            case PanelKeyName.Escape:
                return PanelKey.Close;
            case PanelKeyName.Backspace:
                Backspace();
                return PanelKey.Handled;
            default:
                return PanelKey.NotHandled;
        }
    }

    // Substring match on the titles, ignoring case and accents, so "é" finds "e" and the reverse.
    // The titles come from the core in English, so the invariant rules apply: under tr-TR the user's
    // culture folds a capital I to a dotless one, and a filter typed in capitals would miss every title
    // with a lowercase i.
    private void Apply()
    {
        var compare = CultureInfo.InvariantCulture.CompareInfo;
        Items = Filter.Length == 0
            ? _all
            : _all.Where(a => compare.IndexOf(a.Title, Filter, CompareOptions.IgnoreCase | CompareOptions.IgnoreNonSpace) >= 0).ToList();
        Selected = Items.Count > 0 ? 0 : -1;
    }
}

/// <summary>The keys the panel reads.</summary>
public enum PanelKeyName
{
    /// <summary>Any other key.</summary>
    Other,
    /// <summary>Up.</summary>
    Up,
    /// <summary>Down.</summary>
    Down,
    /// <summary>Enter.</summary>
    Enter,
    /// <summary>Esc.</summary>
    Escape,
    /// <summary>Backspace.</summary>
    Backspace,
}
