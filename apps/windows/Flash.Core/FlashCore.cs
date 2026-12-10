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
}
