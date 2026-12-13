using Flash.App.Launcher;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Dedicated Settings → Widgets page: live preview strip of enabled Root Search widgets, master opt-in
/// toggle (off by default), compact and shortcut keycap toggles, built-in widget enable/reorder rows
/// (Next Event, Now Playing, Pinned Notes, AI Sessions — zero Focus widget), and plugin widget slots.
/// </summary>
internal sealed partial class WidgetsPage : UserControl
{
    private readonly WidgetsPageModel _model;
    private readonly StackPanel _body = new();
    private string? _pluginSlotsDraft;

    public WidgetsPage(SettingsPageHost host, WidgetsPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var w = _model.Widgets;
        _body.Children.Clear();
        _body.Children.Add(Title("Widgets"));

        _body.Children.Add(PreviewCard(w));

        _body.Children.Add(Heading("Display"));
        _body.Children.Add(DisplayCard(w));

        _body.Children.Add(Heading("Built-in Widgets"));
        _body.Children.Add(BuiltinsCard(w));

        _body.Children.Add(Heading("Plugin Slots"));
        _body.Children.Add(PluginSlotsCard());
    }

    private UIElement PreviewCard(WidgetsSnapshot w)
    {
        var previewStrip = new WidgetStripControl();
        var shown = previewStrip.Render(w, showOnEmptyRoot: true);
        if (!shown)
        {
            return Card(Row(
                "Live Preview",
                Note(w.Enabled ? "No widgets enabled" : "Hidden while off"),
                Note("Turn on Root Search Widgets below to preview your live widget strip above empty Root Search.")));
        }
        var container = new Border
        {
            Padding = new Thickness(0, FlashTokens.Widgets.StripPadTop, 0, FlashTokens.Widgets.StripPadBottom),
            Child = previewStrip.Root,
        };
        return Card(container);
    }

    private UIElement DisplayCard(WidgetsSnapshot w) => Card(
        Row("Show Root Search Widgets",
            Switch(w.Enabled, "Show Root Search Widgets", on => _ = _model.SetWidgetsEnabled(on), "flash.settings.widgets.enabled"),
            _model.ErrorOf("widgets") is { } err
                ? Error(err)
                : Note("Off by default for a calm launcher. When on, shows translucent live cards above empty Root Search (Alt+1..9).")),
        Row("Compact single-row strip",
            Switch(w.Compact, "Compact single-row strip", _model.SetWidgetsCompact, "flash.settings.widgets.compact"),
            Note("Keeps widgets in one sleek horizontal row above search results.")),
        Row("Show shortcut keycaps",
            Switch(w.ShowShortcuts, "Show shortcut keycaps", _model.SetWidgetsShowShortcuts, "flash.settings.widgets.shortcuts"),
            Note("Displays subtle Alt+1..9 keycaps in the top-right corner of each widget card.")));

    private UIElement BuiltinsCard(WidgetsSnapshot w)
    {
        var enabledOrder = w.Order.ToList();
        var orderedDisplay = new List<string>(enabledOrder);
        foreach (var (id, _) in StudioValues.BuiltinWidgets)
        {
            if (!orderedDisplay.Contains(id, StringComparer.Ordinal))
            {
                orderedDisplay.Add(id);
            }
        }

        var rows = new List<UIElement>();
        foreach (var id in orderedDisplay)
        {
            var widgetId = id;
            var isEnabled = enabledOrder.Contains(widgetId, StringComparer.Ordinal);
            var index = enabledOrder.IndexOf(widgetId);
            var controls = new List<UIElement>
            {
                Switch(isEnabled, StudioValues.WidgetLabel(widgetId), _ => _ = _model.ToggleWidget(widgetId), $"flash.settings.widgets.toggle.{widgetId}"),
            };
            if (isEnabled)
            {
                var up = Button("Up", () => _ = _model.MoveWidget(widgetId, -1), automationId: $"flash.settings.widgets.up.{widgetId}");
                up.IsEnabled = index > 0;
                var down = Button("Down", () => _ = _model.MoveWidget(widgetId, 1), automationId: $"flash.settings.widgets.down.{widgetId}");
                down.IsEnabled = index < enabledOrder.Count - 1;
                controls.Add(up);
                controls.Add(down);
            }
            var caption = isEnabled ? $"Slot {index + 1} · {WidgetDescription(widgetId)}" : $"Hidden · {WidgetDescription(widgetId)}";
            rows.Add(Row(StudioValues.WidgetLabel(widgetId), Buttons(controls.ToArray()), Note(caption)));
        }

        return Card(rows.ToArray());
    }

    private UIElement PluginSlotsCard()
    {
        var pluginField = Field(_pluginSlotsDraft ?? _model.PluginSlotsText, "Optional plugin IDs (comma-separated)", "flash.settings.widgets.plugin-slots");
        pluginField.TextChanged += (_, _) => _pluginSlotsDraft = pluginField.Text;
        return Card(Row(
            "Plugin widget slots",
            Buttons(
                pluginField,
                Button("Save Slots", () =>
                {
                    if (_model.SetPluginSlots(_pluginSlotsDraft ?? pluginField.Text))
                    {
                        _pluginSlotsDraft = null;
                    }
                }, automationId: "flash.settings.widgets.plugin-slots-save")),
            Note("Pin installed plugin IDs into extra widget slots (up to 9 total widgets).")));
    }

    private static string WidgetDescription(string id) => id switch
    {
        "next_event" => "Upcoming calendar meeting with one-click join",
        "now_playing" => "Current media playback with quick play/pause",
        "pinned_notes" => "Jump straight to pinned Flash Notes",
        "ai_sessions" => "Resume your latest Flash AI chat session",
        _ => "Pinned plugin quick-access slot",
    };
}
