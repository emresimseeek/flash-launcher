using Windows.Win32;
using Windows.Win32.System.Com.StructuredStorage;
using Windows.Win32.System.Variant;
using Windows.Win32.UI.Shell.PropertiesSystem;

namespace Flash.App.Platform;

/// <summary>
/// The app id (AUMID) a window carries itself: a desktop app may set one on its windows to group them apart
/// from its process, and it then names the app more surely than the process does.
/// </summary>
internal static unsafe class WindowAppId
{
    /// <summary>The window's own app id, or null when it sets none or cannot be read.</summary>
    public static string? Of(string token)
    {
        if (!Win32WindowManager.TryParseToken(token, out var window))
        {
            return null;
        }
        var iid = IPropertyStore.IID_Guid;
        void* raw = null;
        if (PInvoke.SHGetPropertyStoreForWindow(window, &iid, &raw).Failed || raw == null)
        {
            return null;
        }
        var store = (IPropertyStore*)raw;
        PROPVARIANT value = default;
        try
        {
            var key = PInvoke.PKEY_AppUserModel_ID;
            // A window that sets no id answers S_OK with an empty value.
            if (store->GetValue(&key, &value).Failed || value.vt != VARENUM.VT_LPWSTR)
            {
                return null;
            }
            var text = value.Anonymous.Anonymous.Anonymous.pwszVal;
            return text.Value != null && text.Length > 0 ? text.ToString() : null;
        }
        finally
        {
            _ = PInvoke.PropVariantClear(&value);
            _ = store->Release();
        }
    }
}
