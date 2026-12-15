using Flash.App.Look;
using Flash.Kit.Look;

namespace Flash.App;

/// <summary>Follows the Windows app mode and accent for the System theme and the Windows accent.</summary>
public partial class App
{
    private SystemThemeWatcher? _systemTheme;

    // Before the first palette is applied, so a System theme or Windows accent opens in the right colours.
    private void StartSystemTheme()
    {
        _systemTheme = new SystemThemeWatcher(Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread(), OnSystemLookChanged);
        SystemLook.Current = _systemTheme.Current;
    }

    private void StopSystemTheme()
    {
        _systemTheme?.Dispose();
        _systemTheme = null;
    }

    private void OnSystemLookChanged(SystemLook look)
    {
        SystemLook.Current = look;
        if (_quitting)
        {
            return;
        }
        // Only a theme or accent that follows Windows draws differently; ApplyAppearance repaints nothing otherwise.
        ApplyAppearance();
        // The Appearance picker shows the live mode and the Windows swatch, so an open General page reads them again.
        _settings?.OnSettingsChanged("ui");
    }
}
