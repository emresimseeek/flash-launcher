using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Library-wide calls.</summary>
public static class FlashCore
{
    /// <summary>
    /// The bridge ABI version: 1 for bridge v1. The app was built against
    /// <c>FLASH_ABI_VERSION</c>; another value means a library it cannot use.
    /// </summary>
    public static unsafe uint AbiVersion()
    {
        uint abi;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_version(&abi, &error), error);
        return abi;
    }

    /// <summary>The library build version, such as "0.1.0", for logs and the about box only.</summary>
    public static unsafe string BuildVersion()
    {
        FlashStr version;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_build_version(&version, &error), error);
        return Strings.Read(version);
    }

    /// <summary>Database schema bounds compiled into this build.</summary>
    public readonly record struct StoreSchemaVersion(uint Known, uint MinCompatible);

    /// <summary>Reads this build's known and minimum compatible <c>flash.db</c> schema versions.</summary>
    public static unsafe StoreSchemaVersion SchemaVersion()
    {
        uint known;
        uint minCompat;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_store_schema_version(&known, &minCompat, &error), error);
        return new StoreSchemaVersion(known, minCompat);
    }

    /// <summary>
    /// Backs up and prepares <c>flash.db</c> inside <paramref name="dataDir"/> for an older build
    /// targeting <paramref name="targetVersion"/>. Call only after disposing every <see cref="Core"/>
    /// handle on <paramref name="dataDir"/>.
    /// </summary>
    public static unsafe bool PrepareDowngrade(string dataDir, uint targetVersion)
    {
        ArgumentException.ThrowIfNullOrEmpty(dataDir);
        var bytes = System.Text.Encoding.UTF8.GetBytes(dataDir);
        byte changed;
        FlashError* error = null;
        fixed (byte* ptr = bytes)
        {
            var dirStr = new FlashStr { ptr = ptr, len = (nuint)bytes.Length };
            FlashException.Check(NativeMethods.flash_store_prepare_downgrade(dirStr, targetVersion, &changed, &error), error);
        }
        return changed != 0;
    }
}
