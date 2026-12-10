using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Where a text input came from; same numbers as <c>FlashTextSource</c>.</summary>
public enum TextSource : uint
{
    /// <summary>Text read from the front app's selection.</summary>
    Selection = 1,
    /// <summary>The core takes its newest text clip; the caller passes an empty string.</summary>
    ClipboardHistory = 2,
}

/// <summary>Flags passed to <see cref="Core.SetTextInput"/>.</summary>
[Flags]
public enum TextInputFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Include Turkish case rows.</summary>
    Turkish = NativeMethods.FLASH_TEXT_INPUT_FLAG_TURKISH,
    /// <summary>The selection cannot take a paste, so a transform's Primary action copies.</summary>
    NotEditable = NativeMethods.FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE,
}

public sealed partial class Core
{
    /// <summary>Maximum UTF-8 bytes accepted by <see cref="SetTextInput"/> (1 MiB).</summary>
    public const int TextInputMaxBytes = (int)NativeMethods.FLASH_TEXT_INPUT_MAX_BYTES;

    /// <summary>
    /// Sets the RAM-only text input for <see cref="SearchScope.Text"/> and posts <see cref="ResultsStaleEvent"/>.
    /// </summary>
    public unsafe void SetTextInput(string text, TextSource source, TextInputFlags flags = TextInputFlags.None)
    {
        ArgumentNullException.ThrowIfNull(text);
        var bytes = Encoding.UTF8.GetBytes(text);
        using var lease = Acquire();
        FlashError* error = null;
        fixed (byte* ptr = bytes)
        {
            var status = NativeMethods.flash_text_input_set(
                lease.Raw,
                bytes.Length == 0 ? null : ptr,
                (nuint)bytes.Length,
                (uint)source,
                (uint)flags,
                &error);
            FlashException.Check(status, error);
        }
    }

    /// <summary>Drops the held text input immediately and bumps its generation.</summary>
    public unsafe void ClearTextInput()
    {
        using var lease = Acquire();
        FlashError* error = null;
        var status = NativeMethods.flash_text_input_clear(lease.Raw, &error);
        FlashException.Check(status, error);
    }
}
