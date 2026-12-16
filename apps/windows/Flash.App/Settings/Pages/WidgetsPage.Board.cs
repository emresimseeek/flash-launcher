using System.Globalization;
using Flash.App.Launcher.Widgets;
using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>The active board: one row per enabled widget with its badge, slot, size pills, configure, move and remove.</summary>
internal sealed partial class WidgetsPage
{
    private UIElement BoardCard(WidgetsSnapshot w)
    {
        var ids = _model.ActiveIds;
        if (ids.Count == 0)
        {
            return Card(Row("No active widgets", null, Note("Add widgets from the gallery below; up to nine fit, opened with Alt+1 to Alt+9.")));
        }
        var rows = new List<UIElement>();
        for (var i = 0; i < ids.Count; i++)
        {
            rows.Add(BoardRow(w, ids[i], i + 1));
        }
        return Card([.. rows]);
    }

    private Grid BoardRow(WidgetsSnapshot w, string id, int slot)
    {
        var label = WidgetValues.Label(id);
        var tone = WidgetValues.ToneOf(WidgetValues.Builtin(id)?.Tone ?? "slate");
        var badge = IconBadge.Create(FlashTokens.Settings.CommandIconBox, FlashTokens.Widgets.IconBoxRadius, FlashTokens.Settings.CommandGlyphSize);
        IconBadge.Paint(badge, tone, WidgetLook.Glyph(WidgetValues.Builtin(id)?.Icon ?? "puzzle"));

        var slotPill = new Border
        {
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Keycap),
            Background = WidgetLook.BrushOf("FlashFillKeycapBrush"),
            BorderBrush = WidgetLook.BrushOf("FlashStrokeControlBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            VerticalAlignment = VerticalAlignment.Center,
            Child = WidgetLook.Line(string.Create(CultureInfo.InvariantCulture, $"Alt+{slot}"), FlashTokens.Widgets.KeycapFontSize, "FlashTextSecondaryBrush"),
        };
        var title = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        title.Children.Add(Text(label));
        title.Children.Add(Note(WidgetValues.Builtin(id)?.Description ?? "Plugin widget"));

        var size = Ided(Choices($"widgetSize.{id}", Options(WidgetValues.Sizes), w.SizeOf(id), v => _ = _model.SetSize(id, v), $"flash.settings.widgets.size.{id}"), $"flash.settings.widgets.size.{id}", WidgetValues.Sizes);
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.ControlGap, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
        // Configure leads, so the size pills and the move buttons line up from row to row.
        if (WidgetValues.IsConfigurable(id))
        {
            controls.Children.Add(ConfigureButton(w, id));
        }
        controls.Children.Add(size);
        var up = IconButton(Symbol.Up, "Move up", $"flash.settings.widgets.up.{id}", () => _ = _model.MoveWidget(id, -1));
        up.IsEnabled = _model.CanMove(id, -1);
        var down = IconButton(Symbol.Up, "Move down", $"flash.settings.widgets.down.{id}", () => _ = _model.MoveWidget(id, 1));
        if (down.Content is FrameworkElement arrow)
        {
            // The symbol font has an up arrow only; the down arrow is the same glyph turned over.
            arrow.RenderTransformOrigin = new Windows.Foundation.Point(0.5, 0.5);
            arrow.RenderTransform = new Microsoft.UI.Xaml.Media.RotateTransform { Angle = 180 };
        }
        down.IsEnabled = _model.CanMove(id, 1);
        controls.Children.Add(up);
        controls.Children.Add(down);
        controls.Children.Add(IconButton(Symbol.Cancel, $"Remove {label}", $"flash.settings.widgets.toggle.{id}", () => _ = _model.RemoveWidget(id)));

        var grid = new Grid
        {
            MinHeight = FlashTokens.Settings.RowHeight,
            Padding = new Thickness(SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical, SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical),
            ColumnSpacing = SettingsLayout.ColumnGap,
            RowSpacing = SettingsLayout.ControlGap,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(badge);
        Grid.SetColumn(slotPill, 1);
        grid.Children.Add(slotPill);
        Grid.SetColumn(title, 2);
        grid.Children.Add(title);
        Grid.SetColumn(controls, 3);
        grid.Children.Add(controls);
        AutomationProperties.SetAutomationId(grid, $"flash.settings.widgets.row.{id}");
        return grid;
    }

    private static Button IconButton(Symbol symbol, string name, string automationId, Action clicked)
    {
        var button = new Button
        {
            Style = StyleOf("SettingsSecondaryButton"),
            Content = WidgetLook.GlyphBox(symbol, FlashTokens.Settings.CommandGlyphSize, "FlashTextPrimaryBrush"),
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetAutomationId(button, automationId);
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => clicked();
        return button;
    }
}
