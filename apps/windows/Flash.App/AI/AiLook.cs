using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Notes;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.AI;

/// <summary>
/// Shared UI components for Quick AI and AI Chat: cardless assistant Markdown replies with language-tagged
/// recessed code cards + Copy pill, right-aligned user pills with inline <c>@context</c> micro-pills,
/// empty-state starter cards, streaming pulse indicators, and grouped CLI/Local/Cloud model pickers.
/// Every metric and brush comes strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal static class AiLook
{
    /// <summary>Renders Markdown blocks with language-labeled recessed code cards and per-block Copy pills.</summary>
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

    /// <summary>The AI's mark: a sparkle on the magenta jewel, as a circle at <paramref name="size"/>.</summary>
    public static Border AiMark(double size, double glyph) => AiCodeLook.Jewel(Symbol.SolidStar, "Pink", size, size, glyph);

    /// <summary>Right-aligned user prompt bubble with optional inline <c>@context</c> micro-pills.</summary>
    public static Border UserBubble(string text, IReadOnlyList<string> contextTags, string automationId)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        if (contextTags.Count > 0)
        {
            var pills = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            foreach (var tag in contextTags)
            {
                pills.Children.Add(MicroPill(tag, "FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush"));
            }
            stack.Children.Add(pills);
        }
        stack.Children.Add(Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"));
        var bubble = new Border
        {
            MaxWidth = FlashTokens.Ai.BubbleMaxWidth,
            // Neutral graphite, never the accent: the user's own words need no colour to stand out.
            Background = NotesLook.Brush("FlashFillSelectedBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Ai.BubbleRadius),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            HorizontalAlignment = HorizontalAlignment.Right,
            Child = stack,
        };
        AutomationProperties.SetAutomationId(bubble, automationId);
        return bubble;
    }

    /// <summary>Cardless full-width left-aligned assistant reply with avatar badge, model header, streaming dot, and hover-revealed Copy pill.</summary>
    public static StackPanel AssistantReply(
        string text,
        string modelLabel,
        bool isStreaming,
        Action<string> copyCode,
        Action copyReply,
        string automationId)
    {
        var container = new StackPanel
        {
            MaxWidth = FlashTokens.Ai.ContentMaxWidth,
            HorizontalAlignment = HorizontalAlignment.Left,
            Spacing = FlashTokens.Space.S,
        };
        AutomationProperties.SetAutomationId(container, automationId);

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var avatar = AiMark(FlashTokens.Ai.AvatarSize, FlashTokens.Icon.Semantic.TelemetrySize);
        Grid.SetColumn(avatar, 0);
        header.Children.Add(avatar);

        var caption = NotesLook.Line(
            string.IsNullOrWhiteSpace(modelLabel) ? "Flash AI" : modelLabel,
            "SettingsBodyMedium",
            FlashTokens.Font.Size.SectionHeader,
            "FlashTextSecondaryBrush");
        caption.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(caption, 1);
        header.Children.Add(caption);

        if (isStreaming)
        {
            var pulse = StreamingPulse();
            Grid.SetColumn(pulse, 2);
            header.Children.Add(pulse);
        }

        if (!isStreaming && text.Length > 0)
        {
            var copy = NotesLook.Pill(automationId + ".copy", "Copy Reply", copyReply);
            copy.Content = NotesLook.Face(Symbol.Copy, "Copy Reply", "FlashTextSecondaryBrush");
            NotesLook.Paint(copy, isActive: false, "FlashBgWindowBrush");
            copy.Visibility = Visibility.Collapsed;
            Grid.SetColumn(copy, 4);
            header.Children.Add(copy);
            container.PointerEntered += (_, _) => copy.Visibility = Visibility.Visible;
            container.PointerExited += (_, _) => copy.Visibility = Visibility.Collapsed;
        }

        container.Children.Add(header);

        if (text.Length > 0)
        {
            container.Children.Add(Markdown(text, copyCode, automationId));
        }
        else if (isStreaming)
        {
            var thinkingRow = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = FlashTokens.Space.S,
                VerticalAlignment = VerticalAlignment.Center,
            };
            thinkingRow.Children.Add(StreamingPulse());
            thinkingRow.Children.Add(NotesLook.Line("Streaming response…", "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextTertiaryBrush"));
            container.Children.Add(thinkingRow);
        }

        return container;
    }

    /// <summary>Compact 3-dot streaming pulse indicator built strictly from design tokens.</summary>
    public static StackPanel StreamingPulse()
    {
        var dots = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        dots.Children.Add(PulseDot("FlashAccentFillBrush"));
        dots.Children.Add(PulseDot("FlashAccentTextBrush"));
        dots.Children.Add(PulseDot("FlashTextTertiaryBrush"));
        return dots;
    }

    /// <summary>
    /// Centered empty state: the magenta AI jewel, the question, and a 2x2 grid of starter cards, each with
    /// its own jewel tone so the four read apart at a glance.
    /// </summary>
    public static StackPanel EmptyStarterCards(Action<string, string?> onPick)
    {
        var hero = new StackPanel
        {
            MaxWidth = FlashTokens.Ai.BubbleMaxWidth,
            HorizontalAlignment = HorizontalAlignment.Center,
            Spacing = FlashTokens.Space.M,
            Padding = new Thickness(FlashTokens.Space.L),
        };
        AutomationProperties.SetAutomationId(hero, "flash.ai.empty");
        var mark = AiCodeLook.Jewel(Symbol.SolidStar, "Pink", FlashTokens.Connect.IconBoxSize, FlashTokens.Connect.IconBoxRadius, FlashTokens.Icon.Semantic.StripSize);
        mark.HorizontalAlignment = HorizontalAlignment.Center;
        var title = NotesLook.Line("What should we work on?", "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush");
        title.HorizontalAlignment = HorizontalAlignment.Center;
        var subtitle = NotesLook.Line("Ask a CLI agent, a local model or a cloud model. Press + to attach context.", "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        subtitle.HorizontalAlignment = HorizontalAlignment.Center;
        subtitle.TextWrapping = TextWrapping.Wrap;
        subtitle.TextAlignment = TextAlignment.Center;
        hero.Children.Add(mark);
        hero.Children.Add(title);
        hero.Children.Add(subtitle);

        var grid = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            RowSpacing = FlashTokens.Space.S,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        (string Title, string Caption, string Prompt, string Tag, Symbol Icon, string Tone)[] starters =
        [
            ("Summarize @clipboard", "Distill copied text into key points", "Summarize @clipboard into concise key points.", "@clipboard", Symbol.Paste, "Yellow"),
            ("Explain @screen", "Analyze what is visible right now", "Explain what is on @screen and suggest next steps.", "@screen", Symbol.Camera, "Blue"),
            ("Review @selection", "Spot bugs, edge cases and polish", "Review @selection for bugs, edge cases and clarity.", "@selection", Symbol.Edit, "Purple"),
            ("Query @mcp tools", "Ask your connected MCP servers", "Inspect my workspace using @mcp tools and list what needs attention.", "@mcp", Symbol.Repair, "Green"),
        ];

        for (var i = 0; i < starters.Length; i++)
        {
            var s = starters[i];
            var words = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
            words.Children.Add(NotesLook.Line(s.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            words.Children.Add(NotesLook.Line(s.Caption, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            var cardContent = new Grid { ColumnSpacing = FlashTokens.Space.S };
            cardContent.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            cardContent.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var badge = AiCodeLook.Jewel(s.Icon, s.Tone, FlashTokens.Widgets.IconBoxSize, FlashTokens.Widgets.IconBoxRadius, FlashTokens.Icon.Semantic.Size);
            Grid.SetColumn(words, 1);
            cardContent.Children.Add(badge);
            cardContent.Children.Add(words);

            var cardBorder = new Border
            {
                Background = NotesLook.Brush("FlashBgCardBrush"),
                BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
                BorderThickness = new Thickness(SettingsLayout.Border),
                CornerRadius = new CornerRadius(FlashTokens.Ai.StarterCardRadius),
                Padding = new Thickness(FlashTokens.Space.M),
                Child = cardContent,
            };
            var button = new Button
            {
                Style = SettingsUi.StyleOf("FooterButtonStyle"),
                Padding = new Thickness(0),
                BorderThickness = new Thickness(0),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Content = cardBorder,
                // The style fixes a footer button's height; a card is as tall as its two lines.
                Height = double.NaN,
            };
            button.PointerEntered += (_, _) =>
            {
                cardBorder.Background = NotesLook.Brush("FlashFillHoverBrush");
                cardBorder.BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush");
            };
            button.PointerExited += (_, _) =>
            {
                cardBorder.Background = NotesLook.Brush("FlashBgCardBrush");
                cardBorder.BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush");
            };
            button.Click += (_, _) => onPick(s.Prompt, s.Tag);
            AutomationProperties.SetAutomationId(button, $"flash.ai.starter.{i}");
            AutomationProperties.SetName(button, s.Title);

            Grid.SetRow(button, i / 2);
            Grid.SetColumn(button, i % 2);
            grid.Children.Add(button);
        }

        hero.Children.Add(grid);
        return hero;
    }

    /// <summary>Compact inline micro-pill badge.</summary>
    public static Border MicroPill(string label, string bgBrushKey, string fgBrushKey) => new()
    {
        Background = NotesLook.Brush(bgBrushKey),
        CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
        Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
        HorizontalAlignment = HorizontalAlignment.Left,
        Child = NotesLook.Line(label, "SettingsNote", FlashTokens.Font.Size.Keycap, fgBrushKey),
    };

    /// <summary>The <c>@context</c> chips; a chip is a toggle that adds or removes its tag.</summary>
    public static StackPanel Chips(ISet<string> chosen, Action<string, bool> toggled, string automationPrefix)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        foreach (var tag in AiValues.ContextTags)
        {
            var isOn = chosen.Contains(tag);
            var chip = NotesLook.Pill($"{automationPrefix}.chip.{tag.TrimStart('@')}", $"Add {tag} context", () => toggled(tag, !chosen.Contains(tag)));
            chip.Content = NotesLook.Line(tag, isOn ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.SectionHeader,
                isOn ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(chip, isOn, "FlashBgCardBrush");
            row.Children.Add(chip);
        }
        return row;
    }

    /// <summary>
    /// A grouped model/agent picker ordered by CLI Agents, Local Servers, then Cloud Providers.
    /// Picking one reports its canonical provider ID and model ID.
    /// </summary>
    public static ComboBox ModelPicker(AiState state, string provider, string model, Action<string, string> picked, string automationId)
    {
        var box = new ComboBox
        {
            MinWidth = FlashTokens.Settings.ControlMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(box, automationId);
        AutomationProperties.SetName(box, "Model or CLI Agent");

        var normalizedProvider = AiValues.ProviderId(provider);
        var ordered = state.Models
            .OrderBy(m => ProviderGroupRank(state.ProviderOf(m.ProviderId)))
            .ToList();
        if (model.Length > 0 && !ordered.Any(m => m.Id == model && m.ProviderId == normalizedProvider))
        {
            ordered.Insert(0, new AiModel { Id = model, Name = model, Provider = normalizedProvider });
        }

        var selected = -1;
        for (var i = 0; i < ordered.Count; i++)
        {
            var p = state.ProviderOf(ordered[i].ProviderId);
            var groupTag = p?.IsCli == true ? "CLI" : p?.IsLocal == true ? "Local" : "Cloud";
            var providerLabel = p?.IsCli == true
                ? AiValues.CliDisplayName(p.Id, p.Name)
                : p?.Name ?? ordered[i].ProviderId;
            box.Items.Add($"[{groupTag}] {providerLabel} · {ordered[i].Name}");
            if (ordered[i].Id == model && ordered[i].ProviderId == normalizedProvider)
            {
                selected = i;
            }
        }
        box.SelectedIndex = selected;
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex >= 0 && box.SelectedIndex < ordered.Count)
            {
                picked(ordered[box.SelectedIndex].ProviderId, ordered[box.SelectedIndex].Id);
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

    private static int ProviderGroupRank(AiProvider? provider) => provider switch
    {
        { IsCli: true } => 0,
        { IsLocal: true } => 1,
        _ => 2,
    };

    private static Ellipse PulseDot(string brushKey) => new()
    {
        Width = FlashTokens.Ai.PulseDotSize,
        Height = FlashTokens.Ai.PulseDotSize,
        Fill = NotesLook.Brush(brushKey),
    };

    private static FrameworkElement Block(MarkdownBlock block, Action<string> copyCode, string copyId) => block.Kind switch
    {
        MarkdownBlockKind.Heading1 => Styled(block.Text, "SettingsPageTitle", FlashTokens.Font.Size.Heading1, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading2 => Styled(block.Text, "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading3 => Styled(block.Text, "SettingsSubheading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Bullet => Beside(Wrapped("•", "SettingsBody", FlashTokens.Font.Size.Body, "FlashAccentTextBrush"),
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush")),
        MarkdownBlockKind.Quote => Beside(new Border { Width = FlashTokens.Page.QuoteBarWidth, Background = NotesLook.Brush("FlashAccentFillBrush") },
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")),
        MarkdownBlockKind.Code => AiCodeLook.CodeBlock(block.Text, block.Language, copyCode, copyId),
        _ => Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"),
    };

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
}
