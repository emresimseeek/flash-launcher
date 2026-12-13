using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.AI;

/// <summary>
/// The chat's composer: one quiet card holding the prompt, with a round <c>+</c> that opens the context menu
/// (no permanent strip of eight chips), the attached <c>@context</c> pills only while something is attached,
/// a neutral edge that brightens a little on focus (never the accent), and a round Send that fills with the
/// accent only when there is something to send.
/// </summary>
internal sealed partial class AiChatWindow
{
    private readonly Border _composerCard = new();
    private Button? _attach;

    private Border BuildComposerCard()
    {
        // The field draws its own frame; the card is the frame here, so the field's (and its focus ring) goes.
        _prompt.BorderThickness = new Thickness(0);
        _prompt.Background = NotesLook.Brush("FlashFillFieldBrush");
        _prompt.GotFocus += (_, _) => PaintComposerEdge(focused: true);
        _prompt.LostFocus += (_, _) => PaintComposerEdge(focused: false);
        _prompt.TextChanged += (_, _) => PaintSend();

        var inner = new StackPanel { Spacing = FlashTokens.Space.S };
        inner.Children.Add(_chips);
        inner.Children.Add(_prompt);

        _attach = Circle("flash.ai.chat.attach", Symbol.Add, "Add context");
        _attach.Flyout = ContextMenu();

        var bottomBar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        foreach (var width in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        var dictate = IconPill("flash.ai.chat.dictate", Symbol.Microphone, "Dictate", () => DictateRequested?.Invoke());
        NotesLook.Paint(dictate, isActive: false, "FlashFillFieldBrush");
        _status.VerticalAlignment = VerticalAlignment.Center;
        _status.TextTrimming = TextTrimming.CharacterEllipsis;
        FrameworkElement[] cells = [_attach, _picker, _status, dictate, _sendButton];
        for (var i = 0; i < cells.Length; i++)
        {
            Grid.SetColumn(cells[i], i);
            bottomBar.Children.Add(cells[i]);
        }
        inner.Children.Add(bottomBar);

        _composerCard.Background = NotesLook.Brush("FlashFillFieldBrush");
        _composerCard.BorderThickness = new Thickness(SettingsLayout.Border);
        _composerCard.CornerRadius = new CornerRadius(FlashTokens.Ai.ComposerRadius);
        _composerCard.Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S);
        _composerCard.Child = inner;
        AutomationProperties.SetAutomationId(_composerCard, "flash.ai.chat.composer");
        PaintComposerEdge(focused: false);
        return new Border
        {
            MaxWidth = FlashTokens.Ai.ContentMaxWidth,
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.Xs, FlashTokens.Space.L, FlashTokens.Space.M),
            Child = _composerCard,
        };
    }

    private void PaintComposerEdge(bool focused) =>
        _composerCard.BorderBrush = NotesLook.Brush(focused ? "FlashTextTertiaryBrush" : "FlashStrokeOverlayBrush");

    // Built each time it opens, so the ticks match what is attached now.
    private MenuFlyout ContextMenu()
    {
        var menu = new MenuFlyout();
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            foreach (var tag in AiValues.ContextTags)
            {
                var item = new ToggleMenuFlyoutItem { Text = tag, IsChecked = _tags.Contains(tag) };
                AutomationProperties.SetAutomationId(item, $"flash.ai.chat.context.{tag.TrimStart('@')}");
                item.Click += (_, _) => OnChip(tag, item.IsChecked);
                menu.Items.Add(item);
            }
        };
        return menu;
    }

    private static Button Circle(string automationId, Symbol symbol, string tip)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Width = FlashTokens.Ai.ActionCircleSize,
            Height = FlashTokens.Ai.ActionCircleSize,
            MinWidth = 0,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(FlashTokens.Ai.ActionCircleSize),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            VerticalAlignment = VerticalAlignment.Center,
            Content = NotesLook.Glyph(symbol, FlashTokens.Font.Size.Keycap, "FlashTextSecondaryBrush"),
        };
        NotesLook.Paint(button, isActive: false, "FlashFillControlBrush");
        AutomationProperties.SetAutomationId(button, automationId);
        AutomationProperties.SetName(button, tip);
        ToolTipService.SetToolTip(button, tip);
        return button;
    }

    // One place decides the Send circle: Stop while this chat streams, the accent when there is text, quiet else.
    private void PaintSend()
    {
        var stream = _ai.Stream;
        var live = stream.Mode == "chat" && stream.IsActive && stream.ChatId.Length > 0 && stream.ChatId == _chatId;
        var ready = _prompt.Text.Trim().Length > 0;
        var (symbol, ink, fill, name) = live
            ? (Symbol.Stop, "FlashTextPrimaryBrush", "FlashFillSelectedElevatedBrush", "Stop")
            : ready
                ? (Symbol.Up, "FlashAccentOnFillBrush", "FlashAccentFillBrush", "Send")
                : (Symbol.Up, "FlashTextTertiaryBrush", "FlashFillControlBrush", "Send");
        _sendButton.Content = NotesLook.Glyph(symbol, FlashTokens.Font.Size.Keycap, ink);
        NotesLook.Paint(_sendButton, isActive: false, fill);
        AutomationProperties.SetName(_sendButton, name);
        ToolTipService.SetToolTip(_sendButton, name);
    }

    private void RenderChips()
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        foreach (var tag in AiValues.ContextTags.Where(_tags.Contains))
        {
            row.Children.Add(AttachedPill(tag));
        }
        if (_ai.PendingImage is not null)
        {
            row.Children.Add(AiLook.MicroPill("Screen attached", "FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush"));
        }
        _chips.Visibility = row.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        _chips.Content = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = row,
        };
    }

    // An attached tag: its name and an x that detaches it.
    private Button AttachedPill(string tag)
    {
        var pill = NotesLook.Pill($"flash.ai.chat.chip.{tag.TrimStart('@')}", $"Remove {tag}", () => OnChip(tag, on: false));
        pill.Content = NotesLook.Face(Symbol.Cancel, tag, "FlashTextSecondaryBrush");
        NotesLook.Paint(pill, isActive: false, "FlashFillControlBrush");
        return pill;
    }

    private void OnChip(string tag, bool on)
    {
        if (on)
        {
            _ = _tags.Add(tag);
        }
        else
        {
            _ = _tags.Remove(tag);
        }
        if (tag == "@screen")
        {
            if (on)
            {
                CaptureRequested?.Invoke(null);
            }
            else
            {
                _ai.ClearScreen();
            }
        }
        RenderChips();
    }
}
