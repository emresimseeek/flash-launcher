using Flash.Core.Native;

namespace Flash.Core;

public sealed partial class Core
{
    /// <summary>Formats a picked sRGB colour (<c>0xRRGGBBAA</c>) into a <see cref="FlashActionKind.CopyText"/>
    /// action with its lower-case hex text. Requires <see cref="CoreFeatures.ColorPicker"/>.</summary>
    public unsafe FlashAction ColorPicked(uint rgba)
    {
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_color_picked(lease.Raw, rgba, &action, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }
}
