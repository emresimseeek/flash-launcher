namespace Flash.Kit.Paste;

/// <summary>The standard clipboard format numbers Flash reads or writes.</summary>
public static class StandardFormats
{
    /// <summary>CF_TEXT.</summary>
    public const uint Text = 1;
    /// <summary>CF_BITMAP, a GDI handle.</summary>
    public const uint Bitmap = 2;
    /// <summary>CF_METAFILEPICT, a GDI handle inside a block.</summary>
    public const uint MetafilePict = 3;
    /// <summary>CF_OEMTEXT.</summary>
    public const uint OemText = 7;
    /// <summary>CF_DIB.</summary>
    public const uint Dib = 8;
    /// <summary>CF_PALETTE, a GDI handle.</summary>
    public const uint Palette = 9;
    /// <summary>CF_UNICODETEXT.</summary>
    public const uint UnicodeText = 13;
    /// <summary>CF_ENHMETAFILE, a GDI handle.</summary>
    public const uint EnhMetafile = 14;
    /// <summary>CF_HDROP.</summary>
    public const uint HDrop = 15;
    /// <summary>CF_LOCALE.</summary>
    public const uint Locale = 16;
    /// <summary>CF_DIBV5.</summary>
    public const uint DibV5 = 17;
    /// <summary>The first registered format.</summary>
    public const uint RegisteredFirst = 0xC000;
}

/// <summary>The registered formats Flash uses, each registered once per process.</summary>
/// <param name="Own">Flash's own format on every temporary write and restore.</param>
/// <param name="Exclude">Keeps every format out of clipboard history and sync.</param>
/// <param name="ViewerIgnore">The clipboard managers' "do not record" convention.</param>
/// <param name="History">A DWORD: 0 keeps the item out of clipboard history.</param>
/// <param name="Cloud">A DWORD: 0 keeps the item from syncing.</param>
public sealed record ClipFormats(uint Own, uint Exclude, uint ViewerIgnore, uint History, uint Cloud)
{
    /// <summary>Flash's own format name.</summary>
    public const string OwnName = "app.flashlauncher.flash.own";

    /// <summary>Registers the names through <paramref name="io"/>.</summary>
    public static ClipFormats Register(IClipboardIo io) => new(
        io.Register(OwnName),
        io.Register("ExcludeClipboardContentFromMonitorProcessing"),
        io.Register("Clipboard Viewer Ignore"),
        io.Register("CanIncludeInClipboardHistory"),
        io.Register("CanUploadToCloudClipboard"));

    /// <summary>A 4-byte DWORD block: never empty, because a zero-byte block reads as discarded.</summary>
    public static byte[] Dword(uint value) => BitConverter.GetBytes(value);
}
