using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Flags describing the state of the currency rates subsystem (<c>FLASH_RATES_FLAG_*</c>).</summary>
[Flags]
public enum RatesFlags : uint
{
    /// <summary>No flags set (feature bit off).</summary>
    None = 0,

    /// <summary><see cref="CoreFeatures.Rates"/> is set and <c>calculator.online_rates</c> is on.</summary>
    Online = NativeMethods.FLASH_RATES_FLAG_ONLINE,

    /// <summary>The app supplied host services so a CoinGecko key can be stored.</summary>
    HostServices = NativeMethods.FLASH_RATES_FLAG_HOST_SERVICES,

    /// <summary>A CoinGecko Demo API key is stored in the OS credential store.</summary>
    KeyStored = NativeMethods.FLASH_RATES_FLAG_KEY_STORED,

    /// <summary>CoinGecko refused the stored key (HTTP 401).</summary>
    KeyRejected = NativeMethods.FLASH_RATES_FLAG_KEY_REJECTED,

    /// <summary>The last keyless CoinGecko request was limited or blocked.</summary>
    KeylessLimited = NativeMethods.FLASH_RATES_FLAG_KEYLESS_LIMITED,
}

/// <summary>Snapshot of the currency rates subsystem returned by <see cref="Core.RatesStatus"/>.</summary>
/// <param name="Flags">Status flag bits.</param>
/// <param name="FiatDate">Newest cached fiat table date as Unix seconds at 00:00 UTC, or 0 when none.</param>
public readonly record struct RatesStatus(RatesFlags Flags, long FiatDate);

public sealed partial class Core
{
    /// <summary>Reads the current currency rates status (loading the disk cache once if not yet loaded). Blocking; never call on the UI thread.</summary>
    public unsafe RatesStatus RatesStatus()
    {
        var raw = new FlashRatesStatus { struct_size = (uint)sizeof(FlashRatesStatus) };
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_rates_status(lease.Raw, &raw, &error);
        }
        FlashException.Check(status, error);
        return new RatesStatus((RatesFlags)raw.flags, raw.fiat_date);
    }

    /// <summary>Stores or deletes (null or empty) the optional CoinGecko Demo API key in the OS credential store. Blocking; never call on the UI thread.</summary>
    public unsafe void SetRatesKey(string? key)
    {
        var bytes = string.IsNullOrEmpty(key) ? [] : Encoding.UTF8.GetBytes(key);
        int osStatus = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.flash_rates_key_set(
                    lease.Raw,
                    bytes.Length == 0 ? null : ptr,
                    (nuint)bytes.Length,
                    &osStatus,
                    &error);
            }
        }
        FlashException.Check(status, error);
    }
}
