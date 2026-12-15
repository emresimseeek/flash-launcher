using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>The Flash Dock card: off until turned on here or by its command; hiding the Windows taskbar is a
/// separate switch with its warning beside it.</summary>
internal sealed partial class GeneralPage
{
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
            Row("Search button", Switch(d.ShowSearchButton, "Show a Search button on the dock", v => shell.UpdateDock(s => s with { ShowSearchButton = v }), "flash.settings.dock-search-button")),
            Row("Search opens", Pick("dockSearchOpens", DockPresets.SearchTargets, d.SearchOpens, v => shell.UpdateDock(s => s with { SearchOpens = v }), "flash.settings.dock-search-opens")),
            Row("Task View button", Switch(d.ShowTaskViewButton, "Show a Task View button on the dock", v => shell.UpdateDock(s => s with { ShowTaskViewButton = v }), "flash.settings.dock-task-view-button")),
            Row("Show Desktop button", Switch(d.ShowDesktopButton, "Show a Show Desktop button at the end of the dock", v => shell.UpdateDock(s => s with { ShowDesktopButton = v }), "flash.settings.dock-show-desktop-button")),
            Row("Icon animation", Pick("dockIconAnimation", DockPresets.IconAnimations, d.IconAnimation, v => shell.UpdateDock(s => s with { IconAnimation = v }), "flash.settings.dock-icon-animation"),
                Note("How icons move on hover, launch, restore and when an app asks for attention.")),
            Row("Genie effect", Switch(d.GenieMinimize, "Minimize into the dock with the genie effect", v => shell.UpdateDock(s => s with { GenieMinimize = v }), "flash.settings.dock-genie"),
                Note("Windows minimized from the dock pour into their icon and flow back out when restored.")),
            Row("Recycle Bin", Switch(d.ShowRecycleBin, "Show the Recycle Bin on the dock", v => shell.UpdateDock(s => s with { ShowRecycleBin = v }), "flash.settings.dock-recycle-bin")),
            // Non-breaking hyphens keep the --restore-taskbar switch whole instead of breaking it after its dashes.
            Row("Hide Windows taskbar", Switch(d.HideNativeTaskbar, "Hide the Windows taskbar while the dock shows", v => shell.UpdateDock(s => s with { HideNativeTaskbar = v }), "flash.settings.dock-hide-taskbar"),
                Warning("The taskbar comes back when the dock or this switch is turned off and when Flash quits. If it ever stays hidden, run Flash with \u2011\u2011restore\u2011taskbar.", "flash.settings.dock-hide-taskbar-warning")));
    }

    private static List<(int Value, string Label)> Indexed(IReadOnlyList<(double Value, string Label)> presets) =>
        [.. presets.Select((p, i) => (i, p.Label))];

    // A radio group that reports every pick, a pick back to the first value included.
    private static StackPanel Pick<T>(string group, IReadOnlyList<(T Value, string Label)> options, T selected, Action<T> picked, string automationId)
    {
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
