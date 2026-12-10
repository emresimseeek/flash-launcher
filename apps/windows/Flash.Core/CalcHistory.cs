using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

public sealed partial class Core
{
    /// <summary>Removes one calculator history entry by its item key; an unknown key throws NotFound.</summary>
    public unsafe void DeleteCalcHistoryEntry(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var keyBytes = Encoding.UTF8.GetBytes(itemKey);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* p = keyBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_calc_history_delete(lease.Raw, p, (nuint)keyBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes every calculator history entry and returns how many rows went.</summary>
    public unsafe ulong ClearCalcHistory()
    {
        ulong removed = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_calc_history_clear(lease.Raw, &removed, &error);
        }
        FlashException.Check(status, error);
        return removed;
    }
}
