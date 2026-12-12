using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Notes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Flash.App.AI;

/// <summary>
/// The parts the Quick AI and AI Chat windows share, built from the Flash tokens and the Notes window's look: an
/// answer drawn as Markdown (headings, bullets, quotes, inline styles and fenced code with its own copy button),
/// the <c>@context</c> chips and the model picker.
/// </summary>
internal static class AiLook
{
    /// <summary>The answer's blocks; every fenced code block carries a button that copies its code.</summary>
    public static StackPanel Markdown(string text, Action<string> copyCode, string automationPrefix)
    {
        var panel = new StackPanel { Spacing = FlashTokens.Space.S };
        var index = 0;
        foreach (var block in NotesText.Blocks(NotesText.WithLineFeeds(text)))
        {
            panel.Children.Add(Block(block, copyCode, $"{automationPrefix}.code-copy.{index}"));
            if (block.Kind == MarkdownBlockKind.Code)
            {
                index++;
            }
        }
        return panel;
    }

    /// <summary>A message bubble: the user's on the accent tint, the assistant's on the card fill.</summary>
    public static Border Bubble(UIElement content, bool isUser) => new()
    {
        Background = NotesLook.Brush(isUser ? "FlashFillSelectedBrush" : "FlashBgCardBrush"),
        BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        CornerRadius = new CornerRadius(FlashTokens.Radius.Popover),
        Padding = new Thickness(FlashTokens.Space.M),
        HorizontalAlignment = isUser ? HorizontalAlignment.Right : HorizontalAlignment.Stretch,
        Child = content,
    };

    /// <summary>The <c>@context</c> chips; a chip is a toggle that adds or removes its tag.</summary>
    public static StackPanel Chips(ISet<string> chosen, Action<string, bool> toggled, string automationPrefix)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        foreach (var tag in AiValues.ContextTags)
        {
            var isOn = chosen.Contains(tag);
            var chip = NotesLook.Pill($"{automationPrefix}.chip.{tag.TrimStart('@')}", $"Add {tag} context", () => toggled(tag, !chosen.Contains(tag)));
            chip.Content = NotesLook.Line(tag, isOn ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer,
                isOn ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(chip, isOn, "FlashBgCardBrush");
            row.Children.Add(chip);
        }
        return row;
    }

    /// <summary>A model picker over the state's models, "provider · model" with the default first; picking one
    /// reports its provider and id.</summary>
    public static ComboBox ModelPicker(AiState state, string provider, string model, Action<string, string> picked, string automationId)
    {
        var box = new ComboBox
        {
            MinWidth = FlashTokens.Settings.ControlMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(box, automationId);
        AutomationProperties.SetName(box, "Model");
        var models = state.Models.ToList();
        if (model.Length > 0 && !models.Any(m => m.Id == model && m.ProviderId == AiValues.ProviderId(provider)))
        {
            models.Insert(0, new AiModel { Id = model, Name = model, Provider = provider });
        }
        var selected = -1;
        for (var i = 0; i < models.Count; i++)
        {
            var name = state.ProviderOf(models[i].ProviderId)?.Name ?? models[i].ProviderId;
            box.Items.Add($"{models[i].Name} · {name}");
            if (models[i].Id == model && models[i].ProviderId == AiValues.ProviderId(provider))
            {
                selected = i;
            }
        }
        box.SelectedIndex = selected;
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex >= 0 && box.SelectedIndex < models.Count)
            {
                picked(models[box.SelectedIndex].ProviderId, models[box.SelectedIndex].Id);
            }
        };
        return box;
    }

    /// <summary>A wrapping line of selectable text.</summary>
    public static TextBlock Wrapped(string text, string style, double size, string brush)
    {
        var line = NotesLook.Line(text, style, size, brush);
        line.TextWrapping = TextWrapping.Wrap;
        line.TextTrimming = TextTrimming.None;
        line.IsTextSelectionEnabled = true;
        line.VerticalAlignment = VerticalAlignment.Top;
        return line;
    }

    private static FrameworkElement Block(MarkdownBlock block, Action<string> copyCode, string copyId) => block.Kind switch
    {
        MarkdownBlockKind.Heading1 => Styled(block.Text, "SettingsPageTitle", FlashTokens.Font.Size.Heading1, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading2 => Styled(block.Text, "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading3 => Styled(block.Text, "SettingsSubheading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Bullet => Beside(Wrapped("•", "SettingsBody", FlashTokens.Font.Size.Body, "FlashAccentTextBrush"),
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush")),
        MarkdownBlockKind.Quote => Beside(new Border { Width = FlashTokens.Page.QuoteBarWidth, Background = NotesLook.Brush("FlashAccentFillBrush") },
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")),
        MarkdownBlockKind.Code => CodeBlock(block.Text, copyCode, copyId),
        _ => Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"),
    };

    // Every block but code draws its inline Markdown, as the Notes preview does.
    private static TextBlock Styled(string text, string style, double size, string brush)
    {
        var line = Wrapped("", style, size, brush);
        foreach (var span in InlineMarkdown.Parse(text))
        {
            var run = new Run { Text = span.Text };
            if (span.Style.HasFlag(InlineStyle.Bold))
            {
                run.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Bold);
            }
            if (span.Style.HasFlag(InlineStyle.Italic))
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            if (span.Style.HasFlag(InlineStyle.Code))
            {
                run.FontFamily = NotesLook.Mono;
                run.FontSize = FlashTokens.Font.Size.Code;
            }
            if (span.Style.HasFlag(InlineStyle.Strikethrough))
            {
                run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            }
            if (span.Link is not { } address)
            {
                line.Inlines.Add(run);
                continue;
            }
            // The parser only links web and mail addresses, so a click hands the system nothing it would run.
            var link = new Hyperlink { NavigateUri = address, Foreground = NotesLook.Brush("FlashAccentTextBrush") };
            link.Inlines.Add(run);
            line.Inlines.Add(link);
        }
        return line;
    }

    private static Grid Beside(FrameworkElement lead, FrameworkElement text)
    {
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(text, 1);
        grid.Children.Add(lead);
        grid.Children.Add(text);
        return grid;
    }

    private static Border CodeBlock(string text, Action<string> copyCode, string copyId)
    {
        var code = Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
        code.FontFamily = NotesLook.Mono;
        var copy = NotesLook.Pill(copyId, "Copy Code", () => copyCode(text));
        copy.Content = NotesLook.Face(Symbol.Copy, "Copy Code", "FlashTextSecondaryBrush");
        NotesLook.Paint(copy, isActive: false, "FlashFillControlBrush");
        copy.HorizontalAlignment = HorizontalAlignment.Right;
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(copy);
        stack.Children.Add(new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = code,
        });
        return new Border
        {
            Background = NotesLook.Brush("FlashBgCardBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.S),
            Child = stack,
        };
    }
}
