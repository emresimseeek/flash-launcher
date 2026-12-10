using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>
/// The badge chips of one plugin list row, drawn in the row template's chip panel where other rows show
/// their kind: each chip its tone's fill and label, and its icon before the label.
/// </summary>
internal sealed class BadgeChipRow
{
    private static readonly Style[] _chips = StylesOf("PluginBadgeChip");
    private static readonly Style[] _texts = StylesOf("PluginBadgeChipText");

    private readonly StackPanel _panel;
    private readonly List<(Border Chip, TextBlock Text, RowIconView Icon)> _parts = [];

    // The owner forgets its chip rows when the list empties, so a recycled panel may still hold chips an
    // earlier one made: they are dropped, so none is shown twice.
    public BadgeChipRow(StackPanel panel)
    {
        _panel = panel;
        _panel.Children.Clear();
    }

    /// <summary>Shows <paramref name="chips"/> in the panel; none collapses it.</summary>
    public void Show(IReadOnlyList<BadgeChip> chips)
    {
        while (_parts.Count < chips.Count)
        {
            var text = new TextBlock();
            var icon = new RowIconView(text, FlashTokens.Space.Xs, FlashTokens.RichUi.BadgeIconSize);
            var chip = new Border
            {
                CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
                Padding = new Thickness(FlashTokens.RichUi.BadgePaddingH, 0, FlashTokens.RichUi.BadgePaddingH, 0),
                Height = FlashTokens.RichUi.BadgeHeight,
                Child = icon.Root,
            };
            _panel.Children.Add(chip);
            _parts.Add((chip, text, icon));
        }
        for (var i = 0; i < _parts.Count; i++)
        {
            var (chip, text, icon) = _parts[i];
            if (i >= chips.Count)
            {
                chip.Visibility = Visibility.Collapsed;
                continue;
            }
            var data = chips[i];
            chip.Visibility = Visibility.Visible;
            chip.Style = _chips[(int)data.Tone];
            text.Style = _texts[(int)data.Tone];
            text.Text = data.Text;
            // A chip keeps its own fill on the selected row, so its icon never takes the selection's colour.
            icon.Bind(data.Icon, selected: false);
        }
        _panel.Visibility = chips.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    private static Style[] StylesOf(string prefix) =>
        [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"{prefix}{tone}Style"))];
}
