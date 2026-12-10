using Microsoft.Win32;

namespace Flash.App.Shell;

/// <summary>The taskbar's own light or dark setting, which can differ from the apps' mode.</summary>
internal static class TaskbarTheme
{
    /// <summary>Whether the taskbar is light; dark when the setting cannot be read, as on a default install.</summary>
    public static bool IsLight()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        return key?.GetValue("SystemUsesLightTheme") is int value && value != 0;
    }
}
