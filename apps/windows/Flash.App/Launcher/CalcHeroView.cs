using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Launcher;

/// <summary>
/// The calculator and currency hero over the rows: what was typed on the left, an arrow, and the answer large on
/// the right with the rate's freshness above it and the row's own Enter words under it. It takes the banner's row
/// slots, so the list below keeps whole rows.
/// </summary>
internal sealed class CalcHeroView
{
    private static readonly Style _microStyle = SettingsUi.StyleOf("CalcHeroMicroStyle");
    private static readonly Style _liveStyle = SettingsUi.StyleOf("CalcHeroLiveStyle");
    private static readonly Style _expressionStyle = SettingsUi.StyleOf("CalcHeroExpressionStyle");
    private static readonly Style _expressionLongStyle = SettingsUi.StyleOf("CalcHeroExpressionLongStyle");
    private static readonly Style _answerStyle = SettingsUi.StyleOf("CalcHeroAnswerStyle");
    private static readonly Style _answerLongStyle = SettingsUi.StyleOf("CalcHeroAnswerLongStyle");

    private readonly PartGrid _root;
    private readonly TextBlock _category;
    private readonly TextBlock _expression;
    private readonly TextBlock _note;
    private readonly Ellipse _dot;
    private readonly TextBlock _label;
    private readonly TextBlock _answer;
    private readonly TextBlock _hint;

    public CalcHeroView()
    {
        _category = new TextBlock { Style = _microStyle, HorizontalAlignment = HorizontalAlignment.Center };
        _expression = new TextBlock { Style = _expressionStyle };
        _note = new TextBlock { Style = SettingsUi.StyleOf("CalcHeroNoteStyle") };
        var left = Column(_category, _expression, _note);
        Grid.SetColumn(left, 0);

        var arrow = new Border
        {
            Style = SettingsUi.StyleOf("CalcHeroArrowStyle"),
            CornerRadius = new CornerRadius(FlashTokens.Launcher.StorePillRadius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = new Viewbox
            {
                Width = FlashTokens.Font.Size.Footer,
                Height = FlashTokens.Font.Size.Footer,
                Child = new SymbolIcon { Symbol = Symbol.Forward, Style = SettingsUi.StyleOf("SurfaceTertiaryGlyphStyle") },
            },
        };
        Grid.SetColumn(arrow, 1);

        _dot = new Ellipse { Style = SettingsUi.StyleOf("CalcHeroDotStyle") };
        _label = new TextBlock { Style = _microStyle };
        var top = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            HorizontalAlignment = HorizontalAlignment.Center,
            Children = { _dot, _label },
        };
        _answer = new TextBlock { Style = _answerStyle };
        AutomationProperties.SetAutomationId(_answer, "flash.calc.hero.answer");
        _hint = new TextBlock { Style = SettingsUi.StyleOf("CalcHeroNoteStyle") };
        var right = Column(top, _answer, _hint);
        Grid.SetColumn(right, 2);

        var card = new Grid { ColumnSpacing = FlashTokens.Space.M };
        card.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        card.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        card.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        card.Children.Add(left);
        card.Children.Add(arrow);
        card.Children.Add(right);

        // The card is the plugin grid's; the grid around it carries the automation id, which a border cannot.
        _root = new PartGrid
        {
            // The gap under the card is the banner's own, so the first row below starts on a row boundary.
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.S),
            Height = PluginHero.Height - FlashTokens.Space.S,
        };
        _root.Children.Add(new Border
        {
            Style = SettingsUi.StyleOf("PluginGridCardStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
            Child = card,
        });
        AutomationProperties.SetAutomationId(_root, "flash.calc.hero");
    }

    /// <summary>The card placed in the launcher's banner slot.</summary>
    public UIElement Root => _root;

    /// <summary>Shows one answer and the words its row's Enter and Ctrl+Enter run.</summary>
    public void Show(CalcHeroContent content, string hint)
    {
        _category.Text = content.Category;
        _expression.Text = content.Expression;
        _expression.Style = content.IsExpressionLong ? _expressionLongStyle : _expressionStyle;
        _note.Text = content.Note;
        _note.Visibility = content.Note.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _label.Text = content.Label;
        _label.Style = content.IsLive ? _liveStyle : _microStyle;
        _dot.Visibility = content.IsLive ? Visibility.Visible : Visibility.Collapsed;
        _answer.Text = content.Answer;
        _answer.Style = content.IsAnswerLong ? _answerLongStyle : _answerStyle;
        _hint.Text = hint;
        _hint.Visibility = hint.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(_root, $"{content.Expression} = {content.Answer}");
    }

    private static StackPanel Column(params UIElement[] parts)
    {
        var column = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        foreach (var part in parts)
        {
            column.Children.Add(part);
        }
        return column;
    }
}
