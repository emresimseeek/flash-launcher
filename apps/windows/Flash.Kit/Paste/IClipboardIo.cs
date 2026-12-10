namespace Flash.Kit.Paste;

/// <summary>What one read of a clipboard format gave.</summary>
public enum FormatRead
{
    /// <summary>The bytes were copied.</summary>
    Read,
    /// <summary>The format has no data (or the call failed).</summary>
    Missing,
    /// <summary>The data is larger than the budget left; nothing was copied.</summary>
    TooBig,
}

/// <summary>
/// The clipboard as the paste service and the watcher use it. Every call runs on the clipboard thread;
/// the app implements it over the Win32 clipboard, the tests fake it.
/// </summary>
public interface IClipboardIo
{
    /// <summary>One attempt to open the clipboard for the thread's own window; retries are the caller's.</summary>
    bool Open();

    /// <summary>Closes it after a successful open.</summary>
    void Close();

    /// <summary>The clipboard's sequence number (0 without clipboard access).</summary>
    uint Sequence();

    /// <summary>Whether a format is on the clipboard, without opening it.</summary>
    bool Has(uint format);

    /// <summary>The formats in the clipboard's own order (open).</summary>
    IReadOnlyList<uint> Formats();

    /// <summary>Whether the clipboard owner's window does not respond (a delayed render would hang).</summary>
    bool OwnerHung();

    /// <summary>Copies one format's bytes when they fit in <paramref name="budget"/> (open).</summary>
    FormatRead Read(uint format, long budget, out byte[] data);

    /// <summary>Empties the clipboard and makes the thread's window its owner (open).</summary>
    bool Empty();

    /// <summary>Puts one format, rendered now, never delayed (open, after <see cref="Empty"/>).</summary>
    bool Put(uint format, ReadOnlySpan<byte> data);

    /// <summary>The id of a registered format; the same name always gives the same id.</summary>
    uint Register(string name);
}
