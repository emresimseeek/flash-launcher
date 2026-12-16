using Flash.App.Look;
using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Icons;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.AI;

/// <summary>
/// Shared UI components for Quick AI, inline Quick AI, Selection AI and AI Chat: cardless assistant replies whose
/// Markdown grows in place while it streams, right-aligned user pills with inline <c>@context</c> micro-pills,
/// empty-state starter cards, the animated thinking pulse, and the model picker over usable models only.
/// Every metric and brush comes strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal static class AiLook
{
    /// <summary>The AI's mark: crisp Flash vector mark on the magenta gradient badge, as a circle at <paramref name="size"/>.</summary>
    public static Border AiMark(double size, double glyph) => BrandBadge(size, size, glyph);

    [WinRT.DynamicWindowsRuntimeCast(typeof(ControlTemplate))]
    private static ControlTemplate? ControlTemplateOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is ControlTemplate ct ? ct : null;

    /// <summary>The AI hero badge: crisp Flash vector mark inside a rounded magenta gradient squircle.</summary>
    public static Border BrandBadge(double size, double radius, double glyph)
    {
        var mark = new ContentControl
        {
            IsTabStop = false,
            Width = glyph,
            Height = glyph,
            Foreground = NotesLook.Brush("FlashIconToneGlyphBrush"),
            Template = ControlTemplateOf("FlashMarkTemplate"),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        return new Border
        {
            Width = size,
            Height = size,
            CornerRadius = new CornerRadius(radius),
            Background = IconBadge.Fill(BadgeTone.Magenta),
            VerticalAlignment = VerticalAlignment.Center,
            Child = mark,
        };
    }

    /// <summary>Right-aligned user prompt bubble with optional inline <c>@context</c> micro-pills and attachment labels.</summary>
    public static Border UserBubble(string text, IReadOnlyList<string> contextTags, string automationId, IReadOnlyList<string>? attachments = null)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        var labels = contextTags.Concat(attachments ?? Array.Empty<string>()).ToList();
        if (labels.Count > 0)
        {
            var pills = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            foreach (var tag in labels)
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

    /// <summary>A kept assistant reply, drawn once.</summary>
    public static StackPanel AssistantReply(string text, string modelLabel, Action<string> copyCode, string automationId)
    {
        var reply = new LiveReply(modelLabel, copyCode, automationId);
        reply.Update(text, isStreaming: false);
        return reply.Root;
    }

    /// <summary>
    /// An assistant reply that grows in place: the header (avatar, model, pulse) is built once, the Markdown only
    /// rebuilds its changed tail, and the thinking pulse shows until the first text arrives.
    /// </summary>
    internal sealed class LiveReply
    {
        private readonly AiMarkdownView _markdown;
        private readonly Border _pulseSlot = new();
        private readonly Border _thinking = new();
        private readonly TextBlock _caption;
        private readonly TextBlock _problem = NotesLook.Line("", "SettingsBody", FlashTokens.Font.Size.Body, "FlashStatusDangerBrush");

        public LiveReply(string modelLabel, Action<string> copyCode, string automationId)
        {
            Root = new StackPanel
            {
                MaxWidth = FlashTokens.Ai.ContentMaxWidth,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                Spacing = FlashTokens.Space.S,
            };
            AutomationProperties.SetAutomationId(Root, automationId);
            _markdown = new AiMarkdownView(copyCode, automationId);

            Header = new Grid { ColumnSpacing = FlashTokens.Space.S };
            foreach (var width in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
            {
                Header.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
            }
            var avatar = AiMark(FlashTokens.Ai.AvatarSize, FlashTokens.Icon.Semantic.TelemetrySize);
            _caption = NotesLook.Line(Label(modelLabel), "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
            Grid.SetColumn(_caption, 1);
            Grid.SetColumn(_pulseSlot, 2);
            Header.Children.Add(avatar);
            Header.Children.Add(_caption);
            Header.Children.Add(_pulseSlot);
            Root.Children.Add(Header);
            Root.Children.Add(_thinking);
            Root.Children.Add(_markdown.Root);
            _problem.TextWrapping = TextWrapping.Wrap;
            _problem.Visibility = Visibility.Collapsed;
            Root.Children.Add(_problem);
        }

        /// <summary>The reply's panel.</summary>
        public StackPanel Root { get; }

        /// <summary>The header row; a caller puts its hover actions in its last column.</summary>
        public Grid Header { get; }

        /// <summary>The answer so far and whether more is coming.</summary>
        public void Update(string text, bool isStreaming)
        {
            _markdown.Update(text);
            var waiting = isStreaming && text.Length == 0;
            var pulsing = isStreaming && text.Length > 0;
            if (waiting != (_thinking.Child is not null))
            {
                _thinking.Child = waiting ? AiThinkingPulse.Create("Thinking…") : null;
            }
            if (pulsing != (_pulseSlot.Child is not null))
            {
                _pulseSlot.Child = pulsing ? AiThinkingPulse.Create() : null;
            }
        }

        /// <summary>Shows why the answer failed under it; an empty message hides the line.</summary>
        public void Fail(string message)
        {
            _problem.Text = message;
            _problem.Visibility = message.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        /// <summary>The failure line for a stream that ended in an error, hidden for any other state.</summary>
        public void FailFrom(AiStream stream) => Fail(stream.Status == AiValues.StatusError ? AiValues.StatusLine(stream) : "");

        /// <summary>Renames the model in the header.</summary>
        public void SetModel(string modelLabel) => _caption.Text = Label(modelLabel);

        private static string Label(string modelLabel) => string.IsNullOrWhiteSpace(modelLabel) ? "Flash AI" : modelLabel;
    }

    /// <summary>
    /// Centered empty state: the branded Flash AI badge, the question, and a 2x2 grid of starter cards, each with
    /// its own jewel tone so the four read apart at a glance.
    /// </summary>
    public static StackPanel EmptyStarterCards(Action<string, string?> onPick, string? subtitleText = null)
    {
        var hero = new StackPanel
        {
            MaxWidth = FlashTokens.Ai.BubbleMaxWidth,
            HorizontalAlignment = HorizontalAlignment.Center,
            Spacing = FlashTokens.Space.M,
            Padding = new Thickness(FlashTokens.Space.L),
        };
        AutomationProperties.SetAutomationId(hero, "flash.ai.empty");
        var mark = BrandBadge(FlashTokens.Connect.IconBoxSize, FlashTokens.Connect.IconBoxRadius, FlashTokens.Icon.Semantic.StripSize);
        mark.HorizontalAlignment = HorizontalAlignment.Center;
        var title = NotesLook.Line("What should we work on?", "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush");
        title.HorizontalAlignment = HorizontalAlignment.Center;
        var subtitle = NotesLook.Line(
            subtitleText ?? "Ask a CLI agent, a local model, or a cloud model. Press + or type @ to attach context.",
            "SettingsNote",
            FlashTokens.Font.Size.Footer,
            "FlashTextSecondaryBrush");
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
    /// The model picker over usable models only (ready, installed or keyed providers), grouped CLI Agents, Local
    /// Servers, then Cloud; the current pick stays listed even when its provider went away, so it never reads blank.
    /// Picking one reports its canonical provider ID and model ID.
    /// </summary>
    public static ComboBox ModelPicker(AiState state, string provider, string model, Action<string, string> picked, string automationId)
    {
        var box = new ComboBox
        {
            Style = SettingsUi.StyleOf("SettingsComboBox"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            MinWidth = FlashTokens.Settings.ControlMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
            UseSystemFocusVisuals = false,
            IsTabStop = false,
        };
        AutomationProperties.SetAutomationId(box, automationId);
        AutomationProperties.SetName(box, "Model or CLI Agent");

        var normalizedProvider = AiValues.ProviderId(provider);
        var ordered = state.UsableModels()
            .OrderBy(m => ProviderGroupRank(state.ProviderOf(m.ProviderId)))
            .ToList();
        if (model.Length > 0 && !ordered.Any(m => m.Id == model && m.ProviderId == normalizedProvider))
        {
            ordered.Insert(0, new AiModel { Id = model, Name = model, Provider = normalizedProvider });
        }
        if (ordered.Count == 0)
        {
            box.Items.Add("No ready model · Settings › AI");
            box.IsEnabled = false;
            box.SelectedIndex = 0;
            return box;
        }

        var selected = -1;
        for (var i = 0; i < ordered.Count; i++)
        {
            box.Items.Add(PickerLabel(state, ordered[i]));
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

    /// <summary>What a picker says for one model: its group, its provider and its name.</summary>
    public static string PickerLabel(AiState state, AiModel model)
    {
        var p = state.ProviderOf(model.ProviderId);
        var group = p?.IsCli == true ? "CLI" : p?.IsLocal == true ? "Local" : "Cloud";
        var providerLabel = p is null ? model.ProviderId : AiValues.DisplayName(p);
        return $"[{group}] {providerLabel} · {model.Name}";
    }

    /// <summary>A compact pill naming the model a surface will use; a click opens the usable models.</summary>
    public static Button ModelPill(AiState state, string provider, string model, Action<string, string> picked, string automationId)
    {
        var shown = model.Length > 0 ? model : "Default model";
        var pill = NotesLook.Pill(automationId, "Model: " + shown, () => { });
        pill.Content = NotesLook.Face(Symbol.Globe, shown, "FlashTextSecondaryBrush");
        NotesLook.Paint(pill, isActive: false, "FlashFillControlBrush");
        var menu = new MenuFlyout();
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            foreach (var m in state.UsableModels().OrderBy(m => ProviderGroupRank(state.ProviderOf(m.ProviderId))))
            {
                var item = new ToggleMenuFlyoutItem
                {
                    Text = PickerLabel(state, m),
                    IsChecked = m.Id == model && m.ProviderId == AiValues.ProviderId(provider),
                };
                item.Click += (_, _) => picked(m.ProviderId, m.Id);
                menu.Items.Add(item);
            }
            if (menu.Items.Count == 0)
            {
                menu.Items.Add(new MenuFlyoutItem { Text = "No ready model · Settings › AI", IsEnabled = false });
            }
        };
        pill.Flyout = menu;
        return pill;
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
}
