using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Clock display hour cycle reported by the host OS.</summary>
public enum HourCycle : uint
{
    /// <summary>Not yet reported or unknown; treated as 24-hour.</summary>
    Unknown = 0,

    /// <summary>12-hour clock (for example, 2:32 PM).</summary>
    Twelve = 12,

    /// <summary>24-hour clock (for example, 14:32).</summary>
    TwentyFour = 24,
}

public sealed partial class Core
{
    /// <summary>Updates the local IANA time zone, clock hour cycle, and optional ISO 4217 regional currency.</summary>
    public unsafe void SetLocale(string? timeZone, HourCycle hourCycle, string? currency = null)
    {
        var tzBytes = string.IsNullOrEmpty(timeZone) ? [] : Encoding.UTF8.GetBytes(timeZone);
        var ccyBytes = string.IsNullOrEmpty(currency) ? [] : Encoding.UTF8.GetBytes(currency);
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* tzPtr = tzBytes)
            fixed (byte* ccyPtr = ccyBytes)
            {
                var raw = new FlashLocale
                {
                    struct_size = (uint)sizeof(FlashLocale),
                    hour_cycle = (uint)hourCycle,
                    time_zone = new FlashStr { ptr = tzPtr, len = (nuint)tzBytes.Length },
                    currency = new FlashStr { ptr = ccyPtr, len = (nuint)ccyBytes.Length },
                };
                status = NativeMethods.flash_locale_set(lease.Raw, &raw, &error);
            }
        }
        FlashException.Check(status, error);
    }
}
