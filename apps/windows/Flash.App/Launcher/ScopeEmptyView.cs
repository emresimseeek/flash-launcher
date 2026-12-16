using Flash.App.Look;
using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>
/// Centered empty-state view for built-in launcher scopes (Snippets, Quicklinks, Clipboard, Files, etc.):
/// displays a tinted squircle icon badge, scope-specific heading, concise subtitle, and an optional CTA button.
/// </summary>
internal sealed class ScopeEmptyView
{
    private readonly Grid _root;
    private readonly Border _badge;
    private readonly TextBlock _title;
    private readonly TextBlock _subtitle;
    private readonly Button _actionButton;
    private string? _settingsPage;

    public ScopeEmptyView()
    {
        _badge = IconBadge.Create(
            FlashTokens.Connect.IconBoxSize,
            FlashTokens.Connect.IconBoxRadius,
            FlashTokens.Icon.Semantic.StripSize);
        _badge.HorizontalAlignment = HorizontalAlignment.Center;

        _title = new TextBlock
        {
            Style = SettingsUi.StyleOf("ScopeEmptyTitleStyle"),
        };
        AutomationProperties.SetAutomationId(_title, "flash.scope.empty.title");

        _subtitle = new TextBlock
        {
            Style = SettingsUi.StyleOf("ScopeEmptySubtitleStyle"),
            MaxWidth = FlashTokens.Ai.BubbleMaxWidth,
        };
        AutomationProperties.SetAutomationId(_subtitle, "flash.scope.empty.subtitle");

        _actionButton = SettingsUi.Button("", () =>
        {
            if (_settingsPage is { Length: > 0 } page)
            {
                OpenSettingsRequested?.Invoke(page);
            }
        }, primary: false, automationId: "flash.scope.empty.action");
        _actionButton.HorizontalAlignment = HorizontalAlignment.Center;
        _actionButton.Margin = new Thickness(0, FlashTokens.Space.S, 0, 0);
        _actionButton.Visibility = Visibility.Collapsed;

        var stack = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(FlashTokens.Space.Xl),
        };
        stack.Children.Add(_badge);
        stack.Children.Add(_title);
        stack.Children.Add(_subtitle);
        stack.Children.Add(_actionButton);

        _root = new Grid
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            Visibility = Visibility.Collapsed,
        };
        _root.Children.Add(stack);
        AutomationProperties.SetAutomationId(_root, "flash.scope.empty");
    }

    /// <summary>The root element mounted inside the launcher list area.</summary>
    public FrameworkElement Root => _root;

    /// <summary>Raised when the user clicks the empty-state Settings CTA button.</summary>
    public event Action<string>? OpenSettingsRequested;

    /// <summary>Shows <paramref name="content"/> centered in the scope body.</summary>
    public void Show(ScopeEmptyContent content)
    {
        IconBadge.Paint(_badge, content.Tone, SymbolNames.Of(content.SymbolName) ?? Symbol.Go);
        _title.Text = content.Title;
        _subtitle.Text = content.Subtitle;
        _subtitle.Visibility = content.Subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _settingsPage = content.SettingsPage;
        if (content.ActionLabel is { Length: > 0 } label && content.SettingsPage is { Length: > 0 })
        {
            _actionButton.Content = NotesLook.Line(label, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush");
            AutomationProperties.SetName(_actionButton, label);
            _actionButton.Visibility = Visibility.Visible;
        }
        else
        {
            _actionButton.Visibility = Visibility.Collapsed;
        }
        _root.Visibility = Visibility.Visible;
    }

    /// <summary>Hides the empty-state view.</summary>
    public void Hide() => _root.Visibility = Visibility.Collapsed;
}
