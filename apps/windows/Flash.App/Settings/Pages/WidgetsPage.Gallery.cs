using Flash.App.Launcher.Widgets;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>The two-column gallery of widgets to add, and the per-widget Configure flyout.</summary>
internal sealed partial class WidgetsPage
{
    private UIElement Gallery(WidgetsSnapshot w, IReadOnlyList<(string Id, string Label, string Description)> items, string automationId)
    {
        var grid = new Grid { ColumnSpacing = SettingsLayout.ColumnGap, RowSpacing = SettingsLayout.ColumnGap };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < items.Count; i++)
        {
            if (i % 2 == 0)
            {
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            var tile = GalleryTile(w, items[i].Id, items[i].Label, items[i].Description);
            Grid.SetRow(tile, i / 2);
            Grid.SetColumn(tile, i % 2);
            grid.Children.Add(tile);
        }
        AutomationProperties.SetAutomationId(grid, automationId);
        return grid;
    }

    // The card itself, drawn by the launcher's renderer: the live card when the widget is on the board, otherwise
    // a card built from its description, over an Add or Remove button.
    private Border GalleryTile(WidgetsSnapshot w, string id, string label, string description)
    {
        var active = _model.IsActive(id);
        var info = WidgetValues.Builtin(id);
        var live = w.Cards.FirstOrDefault(c => c.Id == id);
        var card = (live ?? new WidgetCard
        {
            Id = id,
            Kind = WidgetValues.IsPlugin(id) ? "plugin" : id,
            Title = label,
            Subtitle = description,
            Icon = info?.Icon ?? "puzzle",
            AccentTone = info?.Tone ?? "slate",
            StatusKind = "idle",
        }) with
        { Slot = 0, ColSpan = WidgetValues.Columns / 2 };
        var view = new WidgetCardView(_galleryContext);
        view.Update(card, WidgetValues.ShortcutsOff, altHeld: false);
        _galleryViews.Add(view);
        var preview = view.Root;
        var full = !active && _model.ActiveIds.Count >= StudioValues.MaxWidgetSlots;
        var action = Button(active ? "Remove" : "Add", () => _ = active ? _model.RemoveWidget(id) : _model.AddWidget(id),
            primary: !active, automationId: $"flash.settings.widgets.gallery.{(active ? "remove" : "add")}.{id}");
        action.IsEnabled = !full;
        var state = Note(active ? "On the board" : full ? "All nine slots are in use" : "Not added");
        var footer = new Grid();
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        state.VerticalAlignment = VerticalAlignment.Center;
        footer.Children.Add(state);
        Grid.SetColumn(action, 1);
        footer.Children.Add(action);
        var layout = new Grid { RowSpacing = SettingsLayout.ControlGap };
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        preview.VerticalAlignment = VerticalAlignment.Stretch;
        layout.Children.Add(preview);
        Grid.SetRow(footer, 1);
        layout.Children.Add(footer);
        var body = new Grid();
        body.Children.Add(CardFill());
        body.Children.Add(new Border { Padding = new Thickness(SettingsLayout.RowPadding), Child = layout });
        var frame = new Border
        {
            Style = StyleOf("SettingsCardFrame"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            VerticalAlignment = VerticalAlignment.Stretch,
            Child = body,
        };
        AutomationProperties.SetAutomationId(frame, $"flash.settings.widgets.tile.{id}");
        AutomationProperties.SetName(frame, label);
        return frame;
    }

    private readonly WidgetRenderContext _galleryContext = new() { Interactive = false };

    private Button ConfigureButton(WidgetsSnapshot w, string id)
    {
        var button = Button("Configure", () => { }, automationId: $"flash.settings.widgets.configure.{id}");
        var flyout = new Flyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedRight, Content = ConfigurePanel(w, id) };
        flyout.Opened += (_, _) => FlyoutOpened();
        flyout.Closed += (_, _) => FlyoutClosed();
        button.Flyout = flyout;
        return button;
    }

    private StackPanel ConfigurePanel(WidgetsSnapshot w, string id)
    {
        var cfg = w.ConfigOf(id);
        var panel = new StackPanel { Spacing = SettingsLayout.ControlGap, MinWidth = FlashTokens.Settings.SheetWidth / 2 };
        panel.Children.Add(Text($"{WidgetValues.Label(id)} options", "SettingsHeading"));
        switch (id)
        {
            case "weather":
                var city = Field(WidgetPayload.Str(cfg, "city"), "City, e.g. Istanbul", "flash.settings.widgets.config.weather.city");
                var saved = WidgetPayload.Str(cfg, "city");
                void Commit()
                {
                    var next = city.Text.Trim();
                    if (next != saved)
                    {
                        saved = next;
                        _ = _model.SetConfig("weather", "city", next);
                    }
                }
                city.KeyDown += (_, e) =>
                {
                    if (e.Key == Windows.System.VirtualKey.Enter)
                    {
                        Commit();
                    }
                };
                city.LostFocus += (_, _) => Commit();
                panel.Children.Add(city);
                panel.Children.Add(Note("The forecast is read only while this widget shows, at most every 15 minutes."));
                panel.Children.Add(Picker("weather", "unit", WidgetValues.WeatherUnits, WidgetPayload.Str(cfg, "unit", "c")));
                break;
            case "world_clock":
                panel.Children.Add(Picker("world_clock", "preset", WidgetValues.ClockPresets, WidgetPayload.Str(cfg, "preset", "global_remote")));
                panel.Children.Add(Buttons(
                    Switch(WidgetPayload.Bool(cfg, "hour_12"), "12-hour clock",
                        on => _ = _model.SetConfig("world_clock", "hour_12", on), "flash.settings.widgets.config.world_clock.hour_12"),
                    Text("12-hour clock")));
                break;
            case "focus_timer":
                var current = WidgetPayload.Int(cfg, "default_preset_secs", Flash.Kit.Display.FloatingTimerMetrics.DefaultCountdownSeconds);
                panel.Children.Add(Choices("widgetCfg.focus_timer", Options(WidgetValues.TimerPresets),
                    current.ToString(System.Globalization.CultureInfo.InvariantCulture),
                    v => _ = _model.SetConfig("focus_timer", "default_preset_secs", long.Parse(v, System.Globalization.CultureInfo.InvariantCulture)),
                    "flash.settings.widgets.config.focus_timer.default_preset_secs"));
                break;
            case "pinned_notes":
                panel.Children.Add(Picker("pinned_notes", "mode", WidgetValues.NotesModes, WidgetPayload.Str(cfg, "mode", "auto")));
                break;
            case "system_monitor":
                panel.Children.Add(Picker("system_monitor", "style", WidgetValues.MonitorStyles, WidgetPayload.Str(cfg, "style", "sparkline")));
                break;
            default:
                break;
        }
        // Pickers keep their own width instead of stretching across the flyout.
        foreach (var picker in panel.Children.OfType<StackPanel>())
        {
            picker.HorizontalAlignment = HorizontalAlignment.Left;
        }
        return panel;
    }

    private StackPanel Picker(string id, string key, IReadOnlyList<WidgetChoice> choices, string selected) =>
        Ided(Choices($"widgetCfg.{id}.{key}", Options(choices), selected, v => _ = _model.SetConfig(id, key, v), $"flash.settings.widgets.config.{id}.{key}"), $"flash.settings.widgets.config.{id}.{key}", choices);
}
