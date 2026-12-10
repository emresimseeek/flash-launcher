using Flash.Kit.Display;
using Microsoft.Win32;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// Real Windows theme and wallpaper applier using <see cref="Registry"/> and CsWin32 <c>PInvoke</c>
/// (zero hand-written <c>[LibraryImport]</c> declarations).
/// </summary>
internal sealed unsafe class Win32AutoThemeApplier
{
    private const string PersonalizeSubKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    /// <summary>Applies Windows Light/Dark theme registry keys, broadcasts <c>WM_SETTINGCHANGE</c>, and optionally sets wallpaper.</summary>
    public bool Apply(AutoThemeAppearance target, string? wallpaperPath)
    {
        var lightDword = target == AutoThemeAppearance.Light ? 1 : 0;
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(PersonalizeSubKey, writable: true);
            if (key is null)
            {
                return false;
            }
            key.SetValue("AppsUseLightTheme", lightDword, RegistryValueKind.DWord);
            key.SetValue("SystemUsesLightTheme", lightDword, RegistryValueKind.DWord);
        }
        catch
        {
            return false;
        }

        BroadcastImmersiveColorSet();

        if (AutoThemeModel.ValidateWallpaperPath(wallpaperPath, checkExists: true))
        {
            SetDesktopWallpaper(wallpaperPath!);
        }
        return true;
    }

    private static void BroadcastImmersiveColorSet()
    {
        const string area = "ImmersiveColorSet";
        fixed (char* ptr = area)
        {
            nuint result = 0;
            _ = PInvoke.SendMessageTimeout(
                HWND.HWND_BROADCAST,
                PInvoke.WM_SETTINGCHANGE,
                new WPARAM(0),
                new LPARAM((nint)ptr),
                SEND_MESSAGE_TIMEOUT_FLAGS.SMTO_ABORTIFHUNG,
                1_000,
                &result);
        }
    }

    private static void SetDesktopWallpaper(string fullPath)
    {
        fixed (char* ptr = fullPath)
        {
            _ = PInvoke.SystemParametersInfo(
                SYSTEM_PARAMETERS_INFO_ACTION.SPI_SETDESKWALLPAPER,
                0,
                ptr,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS.SPIF_UPDATEINIFILE
                | SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS.SPIF_SENDCHANGE);
        }
    }
}
