using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.Launcher;

/// <summary>
/// Flagship 2-column calculator and currency hero card: crisp typographic expression on the left,
/// vertical hairline center divider with centered arrow and optional rate caption, dramatic bold answer
/// on the right, and subtle category/unit caption pills underneath — with zero duplicated footer shortcuts.
/// </summary>
internal sealed class CalcHeroView
{
    private static readonly Style _cardStyle = SettingsUi.StyleOf("CalcHeroCardStyle");
    private static readonly Style _cardSelectedStyle = SettingsUi.StyleOf("CalcHeroCardSelectedStyle");
    private static readonly Style _arrowStyle = SettingsUi.StyleOf("CalcHeroArrowStyle");
    private static readonly Style _arrowSelectedStyle = SettingsUi.StyleOf("CalcHeroArrowSelectedStyle");
    private static readonly Style _expressionStyle = SettingsUi.StyleOf("CalcHeroExpressionStyle");
    private static readonly Style _expressionLongStyle = SettingsUi.StyleOf("CalcHeroExpressionLongStyle");
    private static readonly Style _answerStyle = SettingsUi.StyleOf("CalcHeroAnswerStyle");
    private static readonly Style _answerLongStyle = SettingsUi.StyleOf("CalcHeroAnswerLongStyle");

    private readonly PartGrid _root;
    private readonly Border _card;
    private readonly TextBlock _expression;
    private readonly TextBlock _leftPillText;
    private readonly Border _arrowBadge;
    private readonly TextBlock _centerCaption;
    private readonly TextBlock _answer;
    private readonly Ellipse _dot;
    private readonly TextBlock _rightPillText;

    /// <summary>Raised when the user clicks the hero card to select it.</summary>
    public event Action? Selected;

    /// <summary>Raised when the user double-clicks the hero card to run its primary action.</summary>
    public event Action? Activated;

    public CalcHeroView()
    {
        _expression = new TextBlock { Style = _expressionStyle };
        _leftPillText = new TextBlock { Style = SettingsUi.StyleOf("CalcHeroPillTextStyle") };
        var leftPill = Pill(_leftPillText);
        var left = Column(_expression, leftPill);
        Grid.SetColumn(left, 0);

        var centerDivider = new Border { Style = SettingsUi.StyleOf("CalcHeroCenterDividerStyle") };
        Grid.SetColumn(centerDivider, 1);

        var arrowIcon = new Viewbox
        {
            Width = FlashTokens.Font.Size.Footer,
            Height = FlashTokens.Font.Size.Footer,
            HorizontalAlignment = HorizontalAlignment.Center,
            Child = new SymbolIcon { Symbol = Symbol.Forward, Style = SettingsUi.StyleOf("SurfaceSecondaryGlyphStyle") },
        };
        _centerCaption = new TextBlock
        {
            Style = SettingsUi.StyleOf("CalcHeroNoteStyle"),
            Visibility = Visibility.Collapsed,
        };
        var centerStack = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Children = { arrowIcon, _centerCaption },
        };
        _arrowBadge = new Border
        {
            Style = _arrowStyle,
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = centerStack,
        };
        Grid.SetColumn(_arrowBadge, 1);

        _answer = new TextBlock { Style = _answerStyle };
        AutomationProperties.SetAutomationId(_answer, "flash.calc.hero.answer");
        _dot = new Ellipse { Style = SettingsUi.StyleOf("CalcHeroDotStyle"), Visibility = Visibility.Collapsed };
        _rightPillText = new TextBlock { Style = SettingsUi.StyleOf("CalcHeroPillTextStyle") };
        var rightPillContent = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
            Children = { _dot, _rightPillText },
        };
        var rightPill = Pill(rightPillContent);
        var right = Column(_answer, rightPill);
        Grid.SetColumn(right, 2);

        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.Children.Add(left);
        grid.Children.Add(centerDivider);
        grid.Children.Add(_arrowBadge);
        grid.Children.Add(right);

        _card = new Border
        {
            Style = _cardStyle,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = grid,
        };

        _root = new PartGrid
        {
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.S),
            Height = PluginHero.Height - FlashTokens.Space.S,
        };
        _root.Children.Add(_card);
        _root.Tapped += (_, _) => Selected?.Invoke();
        _root.DoubleTapped += (_, _) => Activated?.Invoke();
        AutomationProperties.SetAutomationId(_root, "flash.calc.hero");
    }

    /// <summary>The card placed in the launcher's banner slot.</summary>
    public UIElement Root => _root;

    /// <summary>Renders one calculation or conversion and reflects whether the hero row is currently selected.</summary>
    public void Show(CalcHeroContent content, bool selected)
    {
        var presentation = CalcHero.Describe(content);
        _card.Style = selected ? _cardSelectedStyle : _cardStyle;
        _arrowBadge.Style = selected ? _arrowSelectedStyle : _arrowStyle;

        _expression.Style = content.IsExpressionLong ? _expressionLongStyle : _expressionStyle;
        PopulateExpressionRuns(content.Expression);

        _leftPillText.Text = presentation.LeftBadge;
        _centerCaption.Text = presentation.CenterCaption;
        _centerCaption.Visibility = presentation.CenterCaption.Length == 0 ? Visibility.Collapsed : Visibility.Visible;

        _answer.Text = content.Answer;
        _answer.Style = content.IsAnswerLong ? _answerLongStyle : _answerStyle;
        _dot.Visibility = content.IsLive ? Visibility.Visible : Visibility.Collapsed;
        _rightPillText.Text = presentation.RightBadge;

        AutomationProperties.SetName(_root, $"{content.Expression} = {content.Answer}");
    }

    private void PopulateExpressionRuns(string expression)
    {
        var tokens = CalcHero.TokenizeExpression(expression);
        _expression.Inlines.Clear();
        var muted = Application.Current.Resources.TryGetValue("FlashTextTertiaryBrush", out var b) && b is Brush brush
            ? brush
            : null;
        foreach (var token in tokens)
        {
            var run = new Run { Text = token.Text };
            if (token.IsOperator && muted is not null)
            {
                run.Foreground = muted;
            }
            _expression.Inlines.Add(run);
        }
    }

    private static Border Pill(UIElement content) => new()
    {
        Style = SettingsUi.StyleOf("CalcHeroPillStyle"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
        Child = content,
    };

    private static StackPanel Column(params UIElement[] parts)
    {
        var column = new StackPanel
        {
            Spacing = FlashTokens.Space.M,
            Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        foreach (var part in parts)
        {
            column.Children.Add(part);
        }
        return column;
    }
}
