using Flash.Kit.DesktopShell;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>The Desktop Shell card: Flash Island and Flash Top Bar, both off until turned on here or by their commands.</summary>
internal sealed partial class GeneralPage
{
    private static Border DesktopShellCard(DesktopShellSession shell)
    {
        var s = shell.Settings;
        return Card(
            Row("Flash Island", Switch(s.IslandEnabled, "Show the floating island at the top of the screen", shell.SetIsland, "flash.settings.island"),
                Note("Shows dictation, a running timer or the playing track. Hidden while a game is in front.")),
            Row("Hide island when idle", Switch(s.IslandAutoHide, "Hide the island while nothing runs", shell.SetIslandAutoHide, "flash.settings.island-auto-hide"),
                Note("Off keeps a small pill that opens Flash.")),
            Row("Expand on hover", Switch(s.IslandHoverExpand, "Open the island's card when the pointer rests on it", shell.SetIslandHoverExpand, "flash.settings.island-hover-expand"),
                Note("A click opens it either way.")),
            Row("Ambient glow", Switch(s.IslandAmbient, "Glow in the colour of the cover art or the activity", shell.SetIslandAmbient, "flash.settings.island-ambient")),
            Row("Flash Top Bar", Switch(s.TopBarEnabled, "Show the thin bar across the top of the screen", shell.SetTopBar, "flash.settings.top-bar"),
                Note("The app in front, its menu items, audio, timer and the clock. Hidden while a game is in front.")),
            Row("Reserve screen space", Switch(s.TopBarReserveSpace, "Keep maximized windows below the bar", shell.SetReserveSpace, "flash.settings.top-bar-reserve"),
                Note("The space is given back when the bar hides, during games and when Flash quits.")),
            Row("Show on all monitors", Switch(s.TopBarAllMonitors, "Show a bar on every monitor", shell.SetAllMonitors, "flash.settings.top-bar-all-monitors")),
            Row("App name", Switch(s.TopBarAppName, "Show the name of the app in front", shell.SetTopBarAppName, "flash.settings.top-bar-app-name")),
            Row("Calendar", Switch(s.ShowCalendarChip, "Show the next calendar event on the bar", shell.SetCalendarChip, "flash.settings.top-bar-calendar")),
            Row("Network", Switch(s.ShowNetworkChip, "Show the network and its throughput on the bar", shell.SetNetworkChip, "flash.settings.top-bar-network")),
            Row("Battery", Switch(s.ShowBatteryChip, "Show the battery on the bar", shell.SetBatteryChip, "flash.settings.top-bar-battery"),
                Note("Hidden on computers without a battery.")),
            Row("Brightness", Switch(s.ShowBrightnessChip, "Show the monitor brightness on the bar", shell.SetBrightnessChip, "flash.settings.top-bar-brightness"),
                Note("For monitors that accept brightness changes from Windows.")),
            Row("Weather", Switch(s.ShowWeatherChip, "Show the weather on the bar when it is available", shell.SetWeatherChip, "flash.settings.top-bar-weather")),
            Row("Notifications", Switch(s.ShowNotificationsChip, "Show the unread notification count on the bar", shell.SetNotificationsChip, "flash.settings.top-bar-notifications"),
                Note("Shown only when Windows allows Flash to read notifications.")),
            Row("AI button", Switch(s.ShowAiChip, "Show the Flash AI button on the bar", shell.SetAiChip, "flash.settings.top-bar-ai")),
            Row("Audio", Switch(s.ShowAudioChip, "Show the volume on the bar", shell.SetAudioChip, "flash.settings.top-bar-audio")),
            Row("Timer", Switch(s.ShowTimerChip, "Show a running timer on the bar", shell.SetTimerChip, "flash.settings.top-bar-timer")),
            Row("System load", Switch(s.ShowStatsChip, "Show CPU and memory use on the bar", shell.SetStatsChip, "flash.settings.top-bar-stats"),
                Note("CPU, memory and graphics load, sampled every few seconds, only while the bar shows.")),
            Row("Clock", Switch(s.ShowClockChip, "Show the time and date on the bar", shell.SetClockChip, "flash.settings.top-bar-clock")));
    }
}
