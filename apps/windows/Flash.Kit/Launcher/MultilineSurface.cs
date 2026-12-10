using System.Globalization;
using System.Text;
using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Launcher;

/// <summary>
/// The query text a multiline plugin scope takes: how much of it, with which line breaks, and how it is counted.
/// </summary>
public static class MultilineQuery
{
    /// <summary>
    /// The UTF-8 bytes a multiline scope may send, the plugin protocol's own limit for it. Typing and pasting
    /// stop here, so a huge paste never reaches the field or the core whole.
    /// </summary>
    public const int MaxBytes = 16 * 1024;

    /// <summary>
    /// The field's text with every line break as a single line feed: the text box keeps its own breaks,
    /// and the query, the comparisons with the session and the byte count all use one form.
    /// </summary>
    public static string Normalize(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return text.Contains('\r', StringComparison.Ordinal)
            ? text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n')
            : text;
    }

    /// <summary>The UTF-8 bytes of <paramref name="text"/>.</summary>
    public static int ByteCount(string text) => Encoding.UTF8.GetByteCount(text);

    /// <summary>
    /// The longest start of <paramref name="text"/> that fits <paramref name="maxBytes"/> UTF-8 bytes,
    /// cut between user-perceived characters so no emoji or accent is split. Walks only as far as the budget,
    /// so a pasted megabyte costs no more than the budget.
    /// </summary>
    public static string Cap(string text, int maxBytes = MaxBytes)
    {
        ArgumentNullException.ThrowIfNull(text);
        var end = FitLength(text, Math.Max(maxBytes, 0));
        return end == text.Length ? text : text[..end];
    }

    /// <summary>
    /// The clipboard text a paste uses, line breaks normalized. Only a start long enough to fill the field is
    /// copied and normalized: every character the field keeps costs a byte or more, and a two-unit line break
    /// becomes one, so twice the budget in UTF-16 units always reaches past what has room, and a clipboard of
    /// many megabytes costs no more than that.
    /// </summary>
    public static string PasteText(string clipboard, int maxBytes = MaxBytes)
    {
        ArgumentNullException.ThrowIfNull(clipboard);
        var keep = (2 * Math.Max(maxBytes, 0)) + 2;
        if (clipboard.Length > keep)
        {
            // A surrogate pair cut in two would leave half a character at the end.
            if (char.IsHighSurrogate(clipboard[keep - 1]))
            {
                keep--;
            }
            clipboard = clipboard[..keep];
        }
        return Normalize(clipboard);
    }

    /// <summary>Whether <paramref name="text"/> is over <paramref name="maxBytes"/>.</summary>
    public static bool IsOver(string text, int maxBytes = MaxBytes) => ByteCount(text) > maxBytes;

    /// <summary>
    /// <paramref name="insert"/> put in place of the selection of <paramref name="text"/>, cut so the whole stays
    /// within <paramref name="maxBytes"/>; the caret goes after what was inserted, as a paste leaves it.
    /// </summary>
    public static MultilineEdit Insert(string text, int selectionStart, int selectionLength, string insert, int maxBytes = MaxBytes)
    {
        ArgumentNullException.ThrowIfNull(text);
        ArgumentNullException.ThrowIfNull(insert);
        var start = Math.Clamp(selectionStart, 0, text.Length);
        var length = Math.Clamp(selectionLength, 0, text.Length - start);
        var before = text[..start];
        var after = text[(start + length)..];
        var kept = before + after;
        // A field already over the budget (a backstop never ran) gives no room; it is cut by the caller's backstop.
        var room = Math.Max(maxBytes - ByteCount(kept), 0);
        var fitted = Cap(insert, room);
        return new MultilineEdit(before + fitted + after, start + fitted.Length, fitted, fitted.Length < insert.Length);
    }

    /// <summary>
    /// An edit the text box is about to make, from <paramref name="old"/> to <paramref name="now"/>, redone so it fits:
    /// the changed span is found from the common start and end, and only what was put in is cut. A keystroke past
    /// the limit then inserts nothing, and a large drop keeps what has room, wherever the caret was.
    /// </summary>
    public static MultilineEdit Fit(string old, string now, int maxBytes = MaxBytes)
    {
        ArgumentNullException.ThrowIfNull(old);
        ArgumentNullException.ThrowIfNull(now);
        var shorter = Math.Min(old.Length, now.Length);
        var prefix = 0;
        while (prefix < shorter && old[prefix] == now[prefix])
        {
            prefix++;
        }
        // A surrogate pair is one character: a span never starts or ends inside one.
        if (prefix > 0 && char.IsHighSurrogate(now[prefix - 1]))
        {
            prefix--;
        }
        var suffix = 0;
        while (suffix < shorter - prefix && old[^(suffix + 1)] == now[^(suffix + 1)])
        {
            suffix++;
        }
        if (suffix > 0 && char.IsLowSurrogate(now[^suffix]))
        {
            suffix--;
        }
        return Insert(old, prefix, old.Length - prefix - suffix, now[prefix..^suffix], maxBytes);
    }

    /// <summary>User-perceived characters, as the counter shows them: an emoji or a letter with its accent is one.</summary>
    public static int CharacterCount(string text) =>
        string.IsNullOrEmpty(text) ? 0 : new StringInfo(text).LengthInTextElements;

    /// <summary>
    /// Whether no further character is sure to fit: a character takes up to four bytes, so with less room than
    /// that a keystroke or paste may be refused, and the counter says why.
    /// </summary>
    public static bool AtLimit(string text, int maxBytes = MaxBytes) => maxBytes - ByteCount(Normalize(text)) < 4;

    /// <summary>The counter under the field: its characters, and the limit once the text reached it.</summary>
    public static string Counter(string text, int maxBytes = MaxBytes)
    {
        var normalized = Normalize(text);
        var count = CharacterCount(normalized);
        var words = count == 1 ? "1 character" : $"{count.ToString(CultureInfo.CurrentCulture)} characters";
        return AtLimit(normalized, maxBytes) ? $"{words} · limit reached" : words;
    }

    // UTF-16 length of the longest whole-character start within the budget.
    private static int FitLength(string text, int maxBytes)
    {
        // Every UTF-16 unit is at most three UTF-8 bytes, so a short text needs no walk, and a text within the
        // budget needs only the byte count, which is far cheaper than walking characters.
        if (text.Length <= maxBytes / 3 || ByteCount(text) <= maxBytes)
        {
            return text.Length;
        }
        var used = 0;
        var index = 0;
        while (index < text.Length)
        {
            var step = StringInfo.GetNextTextElementLength(text.AsSpan(index));
            var bytes = Encoding.UTF8.GetByteCount(text.AsSpan(index, step));
            if (used + bytes > maxBytes)
            {
                return index;
            }
            used += bytes;
            index += step;
        }
        return index;
    }
}

/// <summary>A field's text after an edit, where its caret goes, what was put in, and whether that was cut to the limit.</summary>
public readonly record struct MultilineEdit(string Text, int Caret, string Inserted, bool Cut);

/// <summary>The keys the multiline field sees itself before the text box does.</summary>
public enum MultilineKeyName
{
    /// <summary>Enter.</summary>
    Enter,
    /// <summary>Esc.</summary>
    Escape,
    /// <summary>Any other key.</summary>
    Other,
}

/// <summary>What a key in the multiline field does.</summary>
public enum MultilineKeyAction
{
    /// <summary>The text box (or the input method) keeps the key: typing, Shift+Enter's new line.</summary>
    None,
    /// <summary>Runs the primary row's main action, as Enter does in the list.</summary>
    Submit,
    /// <summary>Runs the primary row's alternate action, as Ctrl+Enter does in the list.</summary>
    SubmitAlternate,
    /// <summary>The launcher's Esc: clears the text first, then leaves the scope.</summary>
    Escape,
}

/// <summary>The key rules of the multiline field.</summary>
public static class MultilineKeys
{
    private const int Back = 0x08;
    private const int End = 0x23;
    private const int Home = 0x24;
    private const int Left = 0x25;
    private const int Up = 0x26;
    private const int Right = 0x27;
    private const int Down = 0x28;
    private const int Delete = 0x2E;
    private const int KeyY = 0x59;
    private const int KeyZ = 0x5A;

    /// <summary>
    /// Whether the field keeps <paramref name="virtualKey"/> for editing whatever an entry's shortcut says:
    /// undo and redo, moving and selecting by word or paragraph, deleting by word, and the line and text ends.
    /// A plugin's shortcut on one of these would take a key the user edits with.
    /// </summary>
    public static bool KeepsForEditing(int virtualKey, bool control) => virtualKey switch
    {
        Home or End => true,
        KeyZ or KeyY or Left or Right or Up or Down or Back or Delete => control,
        _ => false,
    };

    /// <summary>
    /// Enter submits and Shift+Enter is a new line; Ctrl+Enter is the alternate pick, as in the list. While an
    /// input method composes, Enter commits and Esc cancels inside it, so neither is taken.
    /// </summary>
    public static MultilineKeyAction Decide(MultilineKeyName key, bool shift, bool control, bool alt, bool composing)
    {
        if (composing)
        {
            return MultilineKeyAction.None;
        }
        return key switch
        {
            MultilineKeyName.Enter when shift || alt => MultilineKeyAction.None,
            MultilineKeyName.Enter => control ? MultilineKeyAction.SubmitAlternate : MultilineKeyAction.Submit,
            MultilineKeyName.Escape => MultilineKeyAction.Escape,
            _ => MultilineKeyAction.None,
        };
    }
}

/// <summary>
/// What the multiline surface draws for a plugin block: the bar's source and target choice, and the result pane
/// built from the first row (the result and its note) and the second (a secondary line, such as a pronunciation).
/// </summary>
public sealed record MultilineSurfaceModel(
    bool IsPrompt,
    string Output,
    string OutputHint,
    string Route,
    string Secondary,
    string SourceLabel,
    string PickerLabel,
    IReadOnlyList<PluginFilterOption> Options,
    int SelectedOption)
{
    /// <summary>The result pane's line when there is no result yet.</summary>
    public const string DefaultOutputHint = "The result appears here";

    /// <summary>Whether the bar has a choice to offer.</summary>
    public bool ShowsPicker => Options.Count > 0;

    /// <summary>Whether the result pane shows a result rather than its hint.</summary>
    public bool HasOutput => Output.Length > 0;

    /// <summary>
    /// Whether the surface stands in for the list: a list block of the plugin scope that asks for multiline input,
    /// rows or none, with no pushed page drawn over it.
    /// </summary>
    public static bool Applies(bool inPluginScope, bool pageOpen, bool hasBlock, BlockLayoutInfo info) =>
        inPluginScope && !pageOpen && hasBlock && info.Kind == BlockLayoutKind.List && info.MultilineInput;

    /// <summary>
    /// Whether the surface is up after a change: what the block asks for, except while an input method composes,
    /// when the field it composes in stays where it is (hiding that field would leave the composition stranded).
    /// A pushed document still covers the surface, since the composition then ends with the field's focus.
    /// </summary>
    public static bool Shown(bool wanted, bool shownNow, bool composing, bool pageOpen) =>
        composing && !pageOpen ? shownNow : wanted;

    /// <summary>
    /// Builds the surface for a block and <paramref name="answered"/>, the text that block answered (not the
    /// field's text, which may already be ahead of it): a blank one is the prompt, whose first row says what to
    /// type, so it is the hint, not a result. Otherwise the first row is the result, its subtitle the route line,
    /// and a second row with a different title the secondary line. The picker shows
    /// <paramref name="pendingFilter"/> while that choice's answer is on its way.
    /// </summary>
    public static MultilineSurfaceModel From(string answered, IRowBlock? block, PluginRichUiState rich, string? pendingFilter = null)
    {
        ArgumentNullException.ThrowIfNull(answered);
        ArgumentNullException.ThrowIfNull(rich);
        var count = block?.Count ?? 0;
        var first = count > 0 ? block!.Record(0) : null;
        var second = count > 1 ? block!.Record(1) : null;
        var prompt = answered.Trim().Length == 0;
        var options = rich.FilterOptions;
        var selected = rich.ChosenFilterIndex(pendingFilter);
        var emptyTitle = rich.EmptyState?.Title is { Length: > 0 } title ? title : DefaultOutputHint;
        if (prompt || first is null)
        {
            return new MultilineSurfaceModel(
                prompt,
                "",
                first is { Title.Length: > 0 } hint ? hint.Title : emptyTitle,
                first?.Subtitle ?? "",
                "",
                "",
                rich.FilterPlaceholder,
                options,
                selected);
        }
        var secondary = second is { Title.Length: > 0 } s && s.Title != first.Title ? s.Title : "";
        return new MultilineSurfaceModel(
            false,
            first.Title,
            emptyTitle,
            first.Subtitle,
            secondary,
            SourceOf(first.Subtitle),
            rich.FilterPlaceholder,
            options,
            selected);
    }

    /// <summary>
    /// The source side of a route line such as <c>Turkish → English · note</c>: the text before the arrow in its
    /// first part, or empty when the line names no route.
    /// </summary>
    public static string SourceOf(string route)
    {
        ArgumentNullException.ThrowIfNull(route);
        var part = route.Split(" · ", 2)[0];
        var arrow = part.IndexOf('→', StringComparison.Ordinal);
        return arrow > 0 ? part[..arrow].Trim() : "";
    }
}

/// <summary>
/// The one-line search field's copy of a session text it cannot hold whole: the field keeps the first line of a
/// multi-line text, and its change event, raised later, must not send that line back as if the user typed it.
/// </summary>
public sealed class OneLineEcho
{
    private string? _sent;
    private string? _shown;

    /// <summary>
    /// The session's <paramref name="sent"/> was written to the field, which read back <paramref name="shown"/>
    /// right after; the field may still cut it to its first line when it raises its change event.
    /// </summary>
    public void Wrote(string sent, string shown)
    {
        _sent = sent;
        _shown = shown;
    }

    /// <summary>
    /// Whether the field's change to <paramref name="fieldText"/> is the echo of the last write: the text sent, what
    /// the field read back, or the text's first line. A write is echoed at most once; any other text is the user's.
    /// </summary>
    public bool IsEcho(string fieldText)
    {
        ArgumentNullException.ThrowIfNull(fieldText);
        var echo = _sent is not null
            && (fieldText == _sent || fieldText == _shown || fieldText == FirstLine(_sent));
        _sent = null;
        _shown = null;
        return echo;
    }

    /// <summary>The text up to its first line break, as a one-line field keeps it.</summary>
    public static string FirstLine(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var end = text.AsSpan().IndexOfAny('\r', '\n');
        return end < 0 ? text : text[..end];
    }
}
