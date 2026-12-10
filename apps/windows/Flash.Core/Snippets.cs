using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>A named text with a typed keyword; the keyword expands while typing anywhere.</summary>
/// <param name="Id">Never reused, even after the snippet is removed.</param>
/// <param name="Name">What the user calls it.</param>
/// <param name="Keyword">The typed trigger, matched exactly and case-sensitively.</param>
/// <param name="Text">The plain text it expands to.</param>
/// <param name="IsDisabled">True when the keyword conflicts with an older snippet's: listed and
/// searchable, never expands.</param>
/// <param name="Tags">LF-joined normalized tags; empty when none.</param>
public readonly record struct Snippet(long Id, string Name, string Keyword, string Text, bool IsDisabled, string Tags = "");

/// <summary>The kind of one typed key; the numbers are the bridge's <c>FlashKeyKind</c>.</summary>
public enum KeyKind : uint
{
    /// <summary>A typed character.</summary>
    Char = 1,
    /// <summary>Backspace.</summary>
    Backspace = 2,
    /// <summary>Return or Enter.</summary>
    Enter = 3,
    /// <summary>A caret move, a click, IME composition: anything that ends a word.</summary>
    Other = 4,
}

/// <summary>One key the key monitor saw.</summary>
/// <param name="Kind">What the key is.</param>
/// <param name="Char">The Unicode scalar for <see cref="KeyKind.Char"/>; unused otherwise.</param>
public readonly record struct KeyEvent(KeyKind Kind, Rune Char)
{
    /// <summary>A typed character.</summary>
    public static KeyEvent Character(Rune c) => new(KeyKind.Char, c);

    /// <summary>Backspace.</summary>
    public static KeyEvent Backspace => new(KeyKind.Backspace, default);

    /// <summary>Return or Enter.</summary>
    public static KeyEvent Enter => new(KeyKind.Enter, default);

    /// <summary>Any other key that ends a word.</summary>
    public static KeyEvent Other => new(KeyKind.Other, default);
}

/// <summary>How the app inserts an expansion; the numbers are the bridge's <c>FlashExpandMode</c>.</summary>
public enum ExpandMode : uint
{
    /// <summary>By synthetic key presses.</summary>
    Type = 1,
    /// <summary>By a clipboard paste.</summary>
    Paste = 2,
}

/// <summary>What a typed key means for the app; <c>default</c> is "nothing to do".</summary>
/// <param name="Expand">True when the app erases and inserts (plain or template).</param>
/// <param name="Erase">Characters (Unicode scalars) to delete before the caret.</param>
/// <param name="Text">The text to insert, or the unrendered template when <paramref name="IsTemplate"/> is true.</param>
/// <param name="Mode">How to insert it (unused when <paramref name="IsTemplate"/> is true).</param>
/// <param name="IsTemplate">True when the app must render <paramref name="Text"/> off the key thread.</param>
/// <param name="KeepDelimiter">True when the app re-emits the triggering delimiter character after expansion.</param>
/// <param name="IsArguments">True when <paramref name="Text"/> is the decimal snippet id to prompt for arguments.</param>
public readonly record struct KeyDecision(
    bool Expand,
    int Erase,
    string Text,
    ExpandMode Mode,
    bool IsTemplate = false,
    bool KeepDelimiter = false,
    bool IsArguments = false);

/// <summary>Per-call OS facts for <see cref="Core.RenderSnippet"/> and <see cref="Core.RenderQuicklink"/>.</summary>
/// <param name="UtcOffsetSeconds">Local time minus UTC now, in seconds (-86399..86399).</param>
/// <param name="ClipboardUnrecorded">True when the user's current clipboard is not in history.</param>
/// <param name="DateWords">67 LF-separated locale lines, or empty for built-in English.</param>
/// <param name="ArgumentValues">Optional argument values in <see cref="Core.ItemArguments"/> order.</param>
public readonly record struct SnippetRenderRequest(
    int UtcOffsetSeconds = 0,
    bool ClipboardUnrecorded = false,
    string DateWords = "",
    IReadOnlyList<string>? ArgumentValues = null);

/// <summary>Output of <see cref="Core.RenderSnippet"/>.</summary>
/// <param name="Text">The rendered text to insert or copy.</param>
/// <param name="CursorAt">UTF-8 byte offset in <paramref name="Text"/> where the caret ends.</param>
/// <param name="Mode">Insertion mode decided from the rendered text.</param>
public readonly record struct RenderedSnippet(string Text, int CursorAt, ExpandMode Mode);

public sealed partial class Core
{
    /// <summary>Adds a snippet and returns its id once it is on disk; a keyword that conflicts with
    /// another snippet's throws InvalidArgument.</summary>
    public unsafe long AddSnippet(string name, string keyword, string text)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(keyword);
        ArgumentNullException.ThrowIfNull(text);
        var nameBytes = Encoding.UTF8.GetBytes(name);
        var keywordBytes = Encoding.UTF8.GetBytes(keyword);
        var textBytes = Encoding.UTF8.GetBytes(text);
        long id = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* k = keywordBytes)
        fixed (byte* t = textBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_snippet_add(
                lease.Raw,
                n,
                (nuint)nameBytes.Length,
                k,
                (nuint)keywordBytes.Length,
                t,
                (nuint)textBytes.Length,
                &id,
                &error);
        }
        FlashException.Check(status, error);
        return id;
    }

    /// <summary>Replaces snippet <paramref name="id"/>'s name, keyword and text.</summary>
    public unsafe void UpdateSnippet(long id, string name, string keyword, string text)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(keyword);
        ArgumentNullException.ThrowIfNull(text);
        var nameBytes = Encoding.UTF8.GetBytes(name);
        var keywordBytes = Encoding.UTF8.GetBytes(keyword);
        var textBytes = Encoding.UTF8.GetBytes(text);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* n = nameBytes)
        fixed (byte* k = keywordBytes)
        fixed (byte* t = textBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_snippet_update(
                lease.Raw,
                id,
                n,
                (nuint)nameBytes.Length,
                k,
                (nuint)keywordBytes.Length,
                t,
                (nuint)textBytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes snippet <paramref name="id"/> and the aliases and hotkey naming it; an unknown id
    /// throws NotFound.</summary>
    public unsafe void RemoveSnippet(long id)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_snippet_remove(lease.Raw, id, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every snippet in id order.</summary>
    public unsafe IReadOnlyList<Snippet> GetSnippets()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_snippet_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Snippets,
            sizeof(FlashSnippetRecord),
            static (record, bytes, textOffset) => new Snippet(
                MemoryMarshal.Read<long>(record),
                ListBlock.Text(record, 16, bytes, textOffset),
                ListBlock.Text(record, 24, bytes, textOffset),
                ListBlock.Text(record, 32, bytes, textOffset),
                (MemoryMarshal.Read<uint>(record[8..]) & NativeMethods.FLASH_SNIPPET_FLAG_DISABLED) != 0,
                record.Length >= sizeof(FlashSnippetRecordV2) ? ListBlock.Text(record, 40, bytes, textOffset) : ""));
    }

    /// <summary>One key the user typed. Call it from one thread, for every key, in order. Almost every
    /// key returns <c>default</c> and allocates nothing; only an expansion copies its text out of the
    /// core's borrowed buffer.</summary>
    public unsafe KeyDecision KeyTyped(KeyEvent key)
    {
        var ch = key.Kind == KeyKind.Char ? (uint)key.Char.Value : 0u;
        FlashKeyDecision decision = default;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_key_typed(lease.Raw, (uint)key.Kind, ch, &decision, &error);
            FlashException.Check(status, error);
            if (decision.kind == (uint)FlashDecisionKind.Expand)
            {
                // Copied while the lease is open: the text is borrowed until the next key or the free.
                var text = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, text, (ExpandMode)decision.mode);
            }
            if (decision.kind == (uint)FlashDecisionKind.ExpandTemplate)
            {
                var template = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, template, default, IsTemplate: true);
            }
            if (decision.kind == (uint)FlashDecisionKind.ExpandThenKey)
            {
                var text = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, text, (ExpandMode)decision.mode, KeepDelimiter: true);
            }
            if (decision.kind == (uint)FlashDecisionKind.ExpandTemplateThenKey)
            {
                var template = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, template, default, IsTemplate: true, KeepDelimiter: true);
            }
            if (decision.kind == (uint)FlashDecisionKind.ExpandArguments)
            {
                var sid = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, sid, default, IsArguments: true);
            }
            if (decision.kind == (uint)FlashDecisionKind.ExpandArgumentsThenKey)
            {
                var sid = Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len);
                return new KeyDecision(true, (int)decision.erase, sid, default, KeepDelimiter: true, IsArguments: true);
            }
            return default;
        }
    }

    /// <summary>Renders a snippet template off the key thread using the OS facts in <paramref name="request"/>.
    /// Requires a core started with <see cref="CoreFeatures.SnippetTemplates"/>.</summary>
    public unsafe RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default)
    {
        ArgumentNullException.ThrowIfNull(text);
        var textBytes = Encoding.UTF8.GetBytes(text);
        var wordsBytes = string.IsNullOrEmpty(request.DateWords)
            ? []
            : Encoding.UTF8.GetBytes(request.DateWords);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        var argValues = request.ArgumentValues ?? [];
        var argBuffers = new byte[argValues.Count][];
        for (var i = 0; i < argValues.Count; i++)
        {
            argBuffers[i] = Encoding.UTF8.GetBytes(argValues[i] ?? "");
        }
        var argHandles = new System.Runtime.InteropServices.GCHandle[argBuffers.Length];
        var argStrs = new FlashStr[argBuffers.Length];
        try
        {
            for (var i = 0; i < argBuffers.Length; i++)
            {
                argHandles[i] = System.Runtime.InteropServices.GCHandle.Alloc(
                    argBuffers[i],
                    System.Runtime.InteropServices.GCHandleType.Pinned);
                argStrs[i] = new FlashStr
                {
                    ptr = (byte*)argHandles[i].AddrOfPinnedObject(),
                    len = (nuint)argBuffers[i].Length,
                };
            }
            fixed (byte* t = textBytes)
            fixed (byte* w = wordsBytes)
            fixed (FlashStr* a = argStrs)
            {
                var raw = new FlashSnippetRenderRequest
                {
                    struct_size = (uint)sizeof(FlashSnippetRenderRequest),
                    flags = request.ClipboardUnrecorded
                        ? NativeMethods.FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED
                        : 0u,
                    utc_offset_s = request.UtcOffsetSeconds,
                    reserved = 0,
                    date_words = new FlashStr { ptr = w, len = (nuint)wordsBytes.Length },
                    argument_values = a,
                    argument_count = (uint)argStrs.Length,
                };
                using var lease = Acquire();
                status = NativeMethods.flash_snippet_render(
                    lease.Raw,
                    t,
                    (nuint)textBytes.Length,
                    &raw,
                    &block,
                    &error);
            }
        }
        finally
        {
            for (var i = 0; i < argHandles.Length; i++)
            {
                if (argHandles[i].IsAllocated)
                {
                    argHandles[i].Free();
                }
            }
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(
            block,
            FlashListKind.SnippetRender,
            sizeof(FlashSnippetRenderRecord),
            static (record, bytes, textOffset) => new RenderedSnippet(
                ListBlock.Text(record, 0, bytes, textOffset),
                (int)MemoryMarshal.Read<uint>(record[8..]),
                (ExpandMode)MemoryMarshal.Read<uint>(record[12..])));
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, $"snippet render returned {items.Count} records", "");
        }
        return items[0];
    }
}
