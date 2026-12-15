using Flash.Kit.DesktopShell;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>The Desktop Shell card: Flash Island and Flash Top Bar, both off until turned on here or by their commands.
/// A new bar shows volume, battery and the clock; every other chip is opt-in below them.</summary>
internal sealed partial class GeneralPage
{
    private static Border DesktopShellCard(DesktopShellSession shell)
    {
        var s = shell.Settings;
        // Saved when the field loses focus or Enter is pressed, so a half-typed name is never looked up.
        var city = Field(s.WeatherCity, "City, e.g. Istanbul", "flash.settings.top-bar-weather-city");
        city.LostFocus += (_, _) => shell.SetWeatherCity(city.Text);
        city.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter)
            {
                shell.SetWeatherCity(city.Text);
            }
        };
        return Card(
            Row("Flash Island", Switch(s.IslandEnabled, "Show the floating island at the top of the screen", shell.SetIsland, "flash.settings.island"),
                Note("Shows dictation, a running timer or the playing track. Hidden while a game is in front.")),
            Row("Hide island when idle", Switch(s.IslandAutoHide, "Hide the island while nothing runs", shell.SetIslandAutoHide, "flash.settings.island-auto-hide"),
                Note("Off keeps a small pill that opens Flash.")),
            Row("Expand on hover", Switch(s.IslandHoverExpand, "Open the island's card when the pointer rests on it", shell.SetIslandHoverExpand, "flash.settings.island-hover-expand"),
                Note("A click opens it either way.")),
            Row("Soft sheen", Switch(s.IslandAmbient, "Show a faint warm sheen behind the island while something runs", shell.SetIslandAmbient, "flash.settings.island-ambient")),
            Row("Flash Top Bar", Switch(s.TopBarEnabled, "Show the thin bar across the top of the screen", shell.SetTopBar, "flash.settings.top-bar"),
                Note("The app in front, volume, battery and the clock. Hidden while a game is in front.")),
            Row("Reserve screen space", Switch(s.TopBarReserveSpace, "Keep maximized windows below the bar", shell.SetReserveSpace, "flash.settings.top-bar-reserve"),
                Note("The space is given back when the bar hides, during games and when Flash quits.")),
            Row("Show on all monitors", Switch(s.TopBarAllMonitors, "Show a bar on every monitor", shell.SetAllMonitors, "flash.settings.top-bar-all-monitors")),
            Row("App name", Switch(s.TopBarAppName, "Show the name of the app in front", shell.SetTopBarAppName, "flash.settings.top-bar-app-name")),
            Row("Audio", Switch(s.ShowAudioChip, "Show the volume on the bar", shell.SetAudioChip, "flash.settings.top-bar-audio")),
            Row("Battery", Switch(s.ShowBatteryChip, "Show the battery on the bar", shell.SetBatteryChip, "flash.settings.top-bar-battery"),
                Note("Hidden on computers without a battery.")),
            Row("Clock", Switch(s.ShowClockChip, "Show the time and date on the bar", shell.SetClockChip, "flash.settings.top-bar-clock")),
            Row("More on the bar", null, Note("Off until you want them.")),
            Row("Calendar", Switch(s.ShowCalendarChip, "Show the next calendar event on the bar", shell.SetCalendarChip, "flash.settings.top-bar-calendar")),
            Row("Network", Switch(s.ShowNetworkChip, "Show the network and its throughput on the bar", shell.SetNetworkChip, "flash.settings.top-bar-network"),
                Note("Its card has Wi-Fi and Bluetooth switches.")),
            Row("Brightness", Switch(s.ShowBrightnessChip, "Show the monitor brightness on the bar", shell.SetBrightnessChip, "flash.settings.top-bar-brightness"),
                Note("For monitors that accept brightness changes from Windows.")),
            Row("System load", Switch(s.ShowStatsChip, "Show CPU and memory use on the bar", shell.SetStatsChip, "flash.settings.top-bar-stats"),
                Note("CPU, memory and graphics load, sampled every few seconds, only while the bar shows.")),
            Row("Weather", Switch(s.ShowWeatherChip, "Show the weather on the bar when it is available", shell.SetWeatherChip, "flash.settings.top-bar-weather"),
                Note("Only the city's name and place are sent, to a free forecast service, while the chip is on.")),
            Row("Weather city", city),
            Row("Notifications", Switch(s.ShowNotificationsChip, "Show the unread notification count on the bar", shell.SetNotificationsChip, "flash.settings.top-bar-notifications"),
                Note("Shown only when Windows allows Flash to read notifications.")),
            Row("Privacy dots", Switch(s.ShowPrivacyDots, "Show a dot while the microphone or camera is in use", shell.SetPrivacyDots, "flash.settings.top-bar-privacy"),
                Note("Amber for the mic, green for the camera. Nothing shows otherwise.")),
            Row("Keep awake", Switch(s.ShowKeepAwakeChip, "Show the keep awake switch on the bar", shell.SetKeepAwakeChip, "flash.settings.top-bar-keep-awake"),
                Note("Click the cup to keep the screen on. Stops when you click it again or Flash quits.")),
            Row("Wireless battery", Switch(s.ShowWirelessBatteryChip, "Show the charge of your wireless devices on the bar", shell.SetWirelessBatteryChip, "flash.settings.top-bar-wireless-battery"),
                Note("Headsets, mice and keyboards that report a charge. Checked once a minute.")),
            Row("AI button", Switch(s.ShowAiChip, "Show the Flash AI button on the bar", shell.SetAiChip, "flash.settings.top-bar-ai")),
            Row("Timer", Switch(s.ShowTimerChip, "Show a running timer on the bar", shell.SetTimerChip, "flash.settings.top-bar-timer")));
    }
}
