using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Desktop Shell: Flash Dock, Taskbar integration &amp; recovery, Flash Island and Flash Top Bar.</summary>
internal sealed partial class DesktopShellPage : UserControl
{
    private readonly DesktopShellPageModel _model;
    private readonly StackPanel _body = new();

    public DesktopShellPage(SettingsPageHost host, DesktopShellPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();
        if (_model.DesktopShell is not { } shell)
        {
            _body.Children.Add(Card(
                Row("Desktop Shell", Note("Unavailable"),
                    Note("Flash Dock, Flash Island and Flash Top Bar are not active in this session."))));
            return;
        }

        var dockHeading = Heading("Flash Dock");
        dockHeading.Margin = new Thickness(0, 0, 0, SettingsLayout.HeadingGap);
        _body.Children.Add(dockHeading);
        _body.Children.Add(DockCard(shell));

        _body.Children.Add(Heading("Taskbar Integration & Recovery"));
        _body.Children.Add(TaskbarCard(shell));

        _body.Children.Add(Heading("Flash Island"));
        _body.Children.Add(IslandCard(shell));

        _body.Children.Add(Heading("Flash Top Bar"));
        _body.Children.Add(TopBarCard(shell));
    }

    private static Border DockCard(DesktopShellSession shell)
    {
        var d = shell.Settings.Dock;
        return Card(
            Row("Flash Dock", Switch(d.Enabled, "Show the dock on a screen edge", shell.SetDock, "flash.settings.dock"),
                Note("Pinned and running apps, folder stacks and the Recycle Bin. Drop programs or folders on it to add them. Hidden while a game is in front.")),
            Row("Position", Pick("dockEdge", DockPresets.Edges, d.Edge, v => shell.UpdateDock(s => s with { Edge = v }), "flash.settings.dock-edge")),
            Row("Monitors", Pick("dockMonitors", DockPresets.MonitorModes, d.Monitors, v => shell.UpdateDock(s => s with { Monitors = v }), "flash.settings.dock-monitors")),
            Row("Icon size", Pick("dockIconSize", Indexed(DockPresets.IconSizes), DockPresets.Nearest(DockPresets.IconSizes, d.IconSize),
                i => shell.UpdateDock(s => s with { IconSize = DockPresets.IconSizes[i].Value }), "flash.settings.dock-icon-size")),
            Row("Spacing", Pick("dockSpacing", Indexed(DockPresets.Spacings), DockPresets.Nearest(DockPresets.Spacings, d.Spacing),
                i => shell.UpdateDock(s => s with { Spacing = DockPresets.Spacings[i].Value }), "flash.settings.dock-spacing")),
            Row("Magnification", Pick("dockMagnify", Indexed(DockPresets.Magnifications), DockPresets.MagnificationIndex(d),
                i => shell.UpdateDock(s => DockPresets.WithMagnification(s, i)), "flash.settings.dock-magnification"),
                Note("Icons grow under the pointer.")),
            Row("Auto-hide", Pick("dockAutoHide", DockPresets.AutoHideModes, d.AutoHide, v => shell.UpdateDock(s => s with { AutoHide = v }), "flash.settings.dock-auto-hide"),
                Note("Smart hides the dock while a window covers it; move the pointer to the edge to bring it back.")),
            Row("Reserve screen space", Switch(d.ReserveSpace, "Keep maximized windows clear of the dock", v => shell.UpdateDock(s => s with { ReserveSpace = v }), "flash.settings.dock-reserve"),
                Note("Only while the dock is always visible. Given back when it hides, during games and when Flash quits.")),
            Row("Surface", Pick("dockSurface", DockPresets.GlassModes, d.Glass, v => shell.UpdateDock(s => s with { Glass = v }), "flash.settings.dock-surface")),
            Row("Glass tint", Pick("dockGlassTint", Indexed(DockPresets.GlassTints), DockPresets.Nearest(DockPresets.GlassTints, d.GlassOpacity),
                i => shell.UpdateDock(s => s with { GlassOpacity = DockPresets.GlassTints[i].Value }), "flash.settings.dock-glass-tint")),
            Row("Start button", Switch(d.ShowStartButton, "Show a Start button on the dock", v => shell.UpdateDock(s => s with { ShowStartButton = v }), "flash.settings.dock-start-button")),
            Row("File Explorer button", Switch(d.ShowFileExplorerButton, "Show a File Explorer button on the dock", v => shell.UpdateDock(s => s with { ShowFileExplorerButton = v }), "flash.settings.dock-file-explorer-button")),
            Row("Search button", Switch(d.ShowSearchButton, "Show a Search button on the dock", v => shell.UpdateDock(s => s with { ShowSearchButton = v }), "flash.settings.dock-search-button")),
            Row("Search opens", Pick("dockSearchOpens", DockPresets.SearchTargets, d.SearchOpens, v => shell.UpdateDock(s => s with { SearchOpens = v }), "flash.settings.dock-search-opens")),
            Row("Task View button", Switch(d.ShowTaskViewButton, "Show a Task View button on the dock", v => shell.UpdateDock(s => s with { ShowTaskViewButton = v }), "flash.settings.dock-task-view-button")),
            Row("Show Desktop button", Switch(d.ShowDesktopButton, "Show a Show Desktop button at the end of the dock", v => shell.UpdateDock(s => s with { ShowDesktopButton = v }), "flash.settings.dock-show-desktop-button")),
            Row("Icon animation", Pick("dockIconAnimation", DockPresets.IconAnimations, d.IconAnimation, v => shell.UpdateDock(s => s with { IconAnimation = v }), "flash.settings.dock-icon-animation"),
                Note("How icons move on hover, launch, restore and when an app asks for attention.")),
            Row("Genie effect", Switch(d.GenieMinimize, "Minimize into the dock with the genie effect", v => shell.UpdateDock(s => s with { GenieMinimize = v }), "flash.settings.dock-genie"),
                Note("Windows minimized from the dock pour into their icon and flow back out when restored.")),
            Row("Recycle Bin", Switch(d.ShowRecycleBin, "Show the Recycle Bin on the dock", v => shell.UpdateDock(s => s with { ShowRecycleBin = v }), "flash.settings.dock-recycle-bin")));
    }

    private static Border TaskbarCard(DesktopShellSession shell)
    {
        var d = shell.Settings.Dock;
        var hideInfo = new StackPanel { Spacing = SettingsLayout.ControlGap };
        hideInfo.Children.Add(Note("Background tray apps appear in the Top Bar ^ popover (or Dock ^ when Top Bar is off), with a one-click \"Open Windows tray\" fallback for elevated apps."));
        hideInfo.Children.Add(Warning("The taskbar comes back when the dock or this switch is turned off and when Flash quits. If it ever stays hidden, run Flash with \u2011\u2011restore\u2011taskbar.", "flash.settings.dock-hide-taskbar-warning"));
        return Card(
            // Non-breaking hyphens keep the --restore-taskbar switch whole instead of breaking it after its dashes.
            Row("Hide Windows taskbar", Switch(d.HideNativeTaskbar, "Hide the Windows taskbar while the dock shows", v => shell.UpdateDock(s => s with { HideNativeTaskbar = v }), "flash.settings.dock-hide-taskbar"),
                hideInfo),
            Row("Peek Windows taskbar at bottom-right corner", Switch(d.TrayPeek, "Peek the native Windows taskbar when the pointer rests at the bottom-right corner", v => shell.UpdateDock(s => s with { TrayPeek = v }), "flash.settings.dock-tray-peek"),
                Note("Optional shortcut while the taskbar is hidden.")));
    }

    private static Border IslandCard(DesktopShellSession shell)
    {
        var s = shell.Settings;
        return Card(
            Row("Flash Island", Switch(s.IslandEnabled, "Show the floating island at the top of the screen", shell.SetIsland, "flash.settings.island"),
                Note("Shows dictation, a running timer or the playing track. Hidden while a game is in front.")),
            Row("Hide island when idle", Switch(s.IslandAutoHide, "Hide the island while nothing runs", shell.SetIslandAutoHide, "flash.settings.island-auto-hide"),
                Note("Off keeps a small pill that opens Flash.")),
            Row("Expand on hover", Switch(s.IslandHoverExpand, "Open the island's card when the pointer rests on it", shell.SetIslandHoverExpand, "flash.settings.island-hover-expand"),
                Note("A click opens it either way.")),
            Row("Soft sheen", Switch(s.IslandAmbient, "Show a faint warm sheen behind the island while something runs", shell.SetIslandAmbient, "flash.settings.island-ambient")));
    }

    private static Border TopBarCard(DesktopShellSession shell)
    {
        var s = shell.Settings;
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
            Row("Flash Top Bar", Switch(s.TopBarEnabled, "Show the thin bar across the top of the screen", shell.SetTopBar, "flash.settings.top-bar"),
                Note("The app in front, volume, battery and the clock. Hidden while a game is in front.")),
            Row("Reserve screen space", Switch(s.TopBarReserveSpace, "Keep maximized windows below the bar", shell.SetReserveSpace, "flash.settings.top-bar-reserve"),
                Note("The space is given back when the bar hides, during games and when Flash quits.")),
            Row("Show on all monitors", Switch(s.TopBarAllMonitors, "Show a bar on every monitor", shell.SetAllMonitors, "flash.settings.top-bar-all-monitors")),
            Row("App name", Switch(s.TopBarAppName, "Show the name of the app in front", shell.SetTopBarAppName, "flash.settings.top-bar-app-name")),
            Row("System tray", Switch(s.ShowTrayChip, "Show background tray apps in a glass popover on the bar", shell.SetTrayChip, "flash.settings.top-bar-tray")),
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

    private static List<(int Value, string Label)> Indexed(IReadOnlyList<(double Value, string Label)> presets) =>
        [.. presets.Select((p, i) => (i, p.Label))];

    private static UIElement Pick<T>(string group, IReadOnlyList<(T Value, string Label)> options, T selected, Action<T> picked, string automationId)
    {
        // Four or more options read far calmer as an inline dropdown than a dense wall of segmented bars.
        if (options.Count >= 4)
        {
            var box = Combo();
            AutomationProperties.SetAutomationId(box, automationId);
            var selectedIndex = -1;
            for (var i = 0; i < options.Count; i++)
            {
                box.Items.Add(options[i].Label);
                if (EqualityComparer<T>.Default.Equals(options[i].Value, selected))
                {
                    selectedIndex = i;
                }
            }
            box.SelectedIndex = selectedIndex;
            box.SelectionChanged += (_, _) =>
            {
                if (box.SelectedIndex >= 0 && box.SelectedIndex < options.Count
                    && !EqualityComparer<T>.Default.Equals(options[box.SelectedIndex].Value, selected))
                {
                    picked(options[box.SelectedIndex].Value);
                }
            };
            return box;
        }
        var stack = Segmented();
        AutomationProperties.SetAutomationId(stack, automationId);
        foreach (var (value, label) in options)
        {
            var choice = new RadioButton
            {
                Style = StyleOf("SettingsChoice"),
                GroupName = group,
                Content = label,
                IsChecked = EqualityComparer<T>.Default.Equals(value, selected),
                Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
                BorderThickness = new Thickness(SettingsLayout.Border),
            };
            choice.Checked += (_, _) => picked(value);
            stack.Children.Add(choice);
        }
        return stack;
    }
}
