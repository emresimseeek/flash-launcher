using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App.AI;

/// <summary>
/// The chat's composer: one quiet card holding the attachment strip, the <c>@context</c> pills, the prompt and a
/// bottom bar (+ context, the model pill, Tools (N), status, Dictate, Send). Typing <c>/</c> at the start offers
/// the presets, <c>@</c> offers the context tags; Enter or Ctrl+Enter sends as Settings › AI says. Editing a
/// message puts it here with a Cancel. The edge brightens a little on focus (never the accent) and Send fills
/// with the accent only when there is something to send.
/// </summary>
internal sealed partial class AiChatWindow
{
    private readonly Border _composerCard = new();
    private readonly ContentControl _picker = new() { IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly ContentControl _chips = new() { IsTabStop = false, Visibility = Visibility.Collapsed };
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
    private readonly HashSet<string> _tags = new(StringComparer.Ordinal);
    private readonly HashSet<string> _mcpChosen = new(StringComparer.Ordinal);
    private readonly TextBox _prompt;
    private readonly Button _sendButton;
    private readonly Flyout _suggest = new() { Placement = FlyoutPlacementMode.TopEdgeAlignedLeft };
    private readonly ListView _suggestions = new() { SelectionMode = ListViewSelectionMode.Single, MaxHeight = FlashTokens.Ai.InlineMaxHeight };
    private readonly Button _toolsButton;
    private readonly Border _editBanner = new() { Visibility = Visibility.Collapsed };
    private List<(string Label, Action Pick)> _suggestionActions = [];
    private string _editingMessageId = "";
    private Button? _attach;
    private bool _isComposing;

    private Border BuildComposerCard()
    {
        // The field draws its own frame; the card is the frame here, so the field's (and its focus ring) goes.
        _prompt.BorderThickness = new Thickness(0);
        _prompt.Background = NotesLook.Brush("FlashFillFieldBrush");
        _prompt.GotFocus += (_, _) => PaintComposerEdge(focused: true);
        _prompt.LostFocus += (_, _) => PaintComposerEdge(focused: false);
        _prompt.TextChanged += (_, _) =>
        {
            PaintSend();
            Suggest();
        };
        _prompt.Paste += OnPromptPaste;
        _suggest.Content = _suggestions;
        _suggestions.IsItemClickEnabled = true;
        _suggestions.ItemClick += (_, e) =>
        {
            var index = _suggestions.Items.IndexOf(e.ClickedItem);
            PickSuggestion(index >= 0 ? index : _suggestions.SelectedIndex);
        };
        AutomationProperties.SetAutomationId(_suggestions, "flash.ai.chat.suggestions");

        var inner = new StackPanel { Spacing = FlashTokens.Space.S };
        inner.Children.Add(_editBanner);
        inner.Children.Add(_attachmentStrip);
        inner.Children.Add(_chips);
        inner.Children.Add(_prompt);

        _attach = Circle("flash.ai.chat.attach", Symbol.Add, "Add context or a file");
        _attach.Flyout = ContextMenu();

        var bottomBar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        foreach (var width in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        var dictate = IconPill("flash.ai.chat.dictate", Symbol.Microphone, "Dictate", () => DictateRequested?.Invoke());
        NotesLook.Paint(dictate, isActive: false, "FlashFillFieldBrush");
        _status.VerticalAlignment = VerticalAlignment.Center;
        _status.TextTrimming = TextTrimming.CharacterEllipsis;
        FrameworkElement[] cells = [_attach, _picker, _toolsButton, _status, dictate, _sendButton];
        for (var i = 0; i < cells.Length; i++)
        {
            cells[i].VerticalAlignment = VerticalAlignment.Center;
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
        PaintTools();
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
            var file = new MenuFlyoutItem { Text = "Attach a File…", Icon = new SymbolIcon(Symbol.Attach) };
            AutomationProperties.SetAutomationId(file, "flash.ai.chat.context.file");
            file.Click += (_, _) => _ = PickFilesAsync();
            menu.Items.Add(file);
            menu.Items.Add(new MenuFlyoutSeparator());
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

    // Tools (N): which connected MCP servers the chat may call; none ticked means all of them.
    private MenuFlyout ToolsMenu()
    {
        var menu = new MenuFlyout();
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            var servers = McpServers();
            if (servers.Count == 0)
            {
                menu.Items.Add(new MenuFlyoutItem { Text = "No MCP servers connected", IsEnabled = false });
                return;
            }
            var all = new ToggleMenuFlyoutItem { Text = "All Servers", IsChecked = _mcpChosen.Count == 0 };
            all.Click += (_, _) =>
            {
                _mcpChosen.Clear();
                PaintTools();
            };
            menu.Items.Add(all);
            menu.Items.Add(new MenuFlyoutSeparator());
            foreach (var server in servers)
            {
                var item = new ToggleMenuFlyoutItem { Text = server, IsChecked = _mcpChosen.Contains(server) };
                AutomationProperties.SetAutomationId(item, $"flash.ai.chat.tools.{server}");
                item.Click += (_, _) =>
                {
                    if (!_mcpChosen.Remove(server))
                    {
                        _ = _mcpChosen.Add(server);
                    }
                    PaintTools();
                };
                menu.Items.Add(item);
            }
        };
        return menu;
    }

    private void PaintTools()
    {
        var count = _mcpChosen.Count > 0 ? _mcpChosen.Count : McpServers().Count;
        var on = _ai.Current.Routing.AutoMcpTools || _tags.Contains("@mcp") || _mcpChosen.Count > 0;
        var label = $"Tools ({count})";
        _toolsButton.Content = NotesLook.Face(Symbol.Repair, label, on && count > 0 ? "FlashTextPrimaryBrush" : "FlashTextTertiaryBrush");
        NotesLook.Paint(_toolsButton, _mcpChosen.Count > 0, "FlashFillControlBrush");
        AutomationProperties.SetName(_toolsButton, $"MCP tools, {count} servers");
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
        var live = _ai.StreamOf(_streamId) is { IsActive: true } s && s.ChatId == _chatId;
        var ready = _prompt.Text.Trim().Length > 0 || _attachments.Count > 0;
        var (symbol, ink, fill, name) = live
            ? (Symbol.Stop, "FlashTextPrimaryBrush", "FlashFillSelectedElevatedBrush", "Stop")
            : ready
                ? (Symbol.Up, "FlashAccentOnFillBrush", "FlashAccentFillBrush", _editingMessageId.Length > 0 ? "Resend" : "Send")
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
        PaintTools();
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

    // "/" at the start lists the presets; "@" before the caret lists the context tags (never @browser).
    private void Suggest()
    {
        var text = _prompt.Text;
        var caret = Math.Clamp(_prompt.SelectionStart, 0, text.Length);
        var before = text[..caret];
        var tokenStart = before.LastIndexOfAny([' ', '\n', '\r']) + 1;
        var token = before[tokenStart..];
        _suggestionActions = [];
        if (text.StartsWith('/') && !text.Contains(' ', StringComparison.Ordinal))
        {
            var needle = text.TrimStart('/');
            foreach (var command in _ai.Commands().Where(c => c.Title.Contains(needle, StringComparison.OrdinalIgnoreCase)
                || c.Slug.Contains(needle, StringComparison.OrdinalIgnoreCase)).Take(8))
            {
                var label = command.Slug.Length > 0 ? $"/{command.Slug}  {command.Title}" : command.Title;
                _suggestionActions.Add((label, () =>
                {
                    _prompt.Text = command.Prompt.Replace("{selection}", "", StringComparison.Ordinal).Trim() + " ";
                    _prompt.SelectionStart = _prompt.Text.Length;
                }
                ));
            }
        }
        else if (token.StartsWith('@'))
        {
            foreach (var tag in AiValues.ContextTags.Where(t => t.StartsWith(token, StringComparison.OrdinalIgnoreCase) && t != token))
            {
                _suggestionActions.Add((tag, () =>
                {
                    _prompt.Text = text[..tokenStart] + tag + " " + text[caret..];
                    _prompt.SelectionStart = tokenStart + tag.Length + 1;
                    OnChip(tag, on: true);
                }
                ));
            }
        }
        if (_suggestionActions.Count == 0)
        {
            _suggest.Hide();
            return;
        }
        _suggestions.Items.Clear();
        foreach (var (label, _) in _suggestionActions)
        {
            _suggestions.Items.Add(new ListViewItem
            {
                Style = SettingsUi.StyleOf("SettingsListItem"),
                Content = NotesLook.Line(label, "SettingsBody", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"),
            });
        }
        _suggestions.SelectedIndex = 0;
        if (!_suggest.IsOpen)
        {
            _suggest.ShowAt(_prompt, new FlyoutShowOptions { ShowMode = FlyoutShowMode.Transient, Placement = FlyoutPlacementMode.TopEdgeAlignedLeft });
        }
    }

    private void PickSuggestion(int index)
    {
        if (index < 0 || index >= _suggestionActions.Count)
        {
            return;
        }
        _suggest.Hide();
        _suggestionActions[index].Pick();
        _ = _prompt.Focus(FocusState.Programmatic);
    }

    private void BeginEdit(AiMessage message)
    {
        _editingMessageId = message.Id;
        _prompt.Text = message.Content;
        _prompt.SelectionStart = message.Content.Length;
        var banner = new Grid { ColumnSpacing = FlashTokens.Space.S };
        banner.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        banner.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        banner.Children.Add(NotesLook.Line("Editing a message: what followed it is asked again", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        var cancel = Pill("flash.ai.chat.edit-cancel", Symbol.Cancel, "Cancel", CancelEdit);
        Grid.SetColumn(cancel, 1);
        banner.Children.Add(cancel);
        _editBanner.Child = banner;
        _editBanner.Visibility = Visibility.Visible;
        PaintSend();
        _ = _prompt.Focus(FocusState.Programmatic);
    }

    private void CancelEdit()
    {
        if (_editingMessageId.Length == 0)
        {
            return;
        }
        _editingMessageId = "";
        _editBanner.Visibility = Visibility.Collapsed;
        _editBanner.Child = null;
        _prompt.Text = "";
        PaintSend();
    }

    private void SendOrStop()
    {
        if (_ai.StreamOf(_streamId) is { IsActive: true } live && live.ChatId == _chatId)
        {
            _ai.Cancel(_streamId);
            return;
        }
        Send();
    }

    private void Send()
    {
        var prompt = _prompt.Text.Trim();
        if (prompt.Length == 0)
        {
            return;
        }
        if (_ai.NeedsScreen(prompt, (string[])[.. _tags]) && CaptureRequested is { } capture)
        {
            capture(SendNow);
            return;
        }
        SendNow();
    }

    private void SendNow()
    {
        var prompt = _prompt.Text.Trim();
        if (prompt.Length == 0)
        {
            return;
        }
        AiStream? stream;
        if (_editingMessageId.Length > 0)
        {
            stream = _ai.EditChatMessage(_chatId, _editingMessageId, prompt, _provider, _model);
        }
        else
        {
            stream = _ai.SendChat(_chatId, new AiAsk
            {
                Prompt = prompt,
                Provider = _provider,
                Model = _model,
                ContextTags = (string[])[.. _tags],
                Attachments = (AiAttachment[])[.. _attachments],
                McpServers = (string[])[.. _mcpChosen],
                UseMcp = _mcpChosen.Count > 0 ? true : null,
            });
        }
        if (stream is null)
        {
            return;
        }
        _prompt.Text = "";
        _ = _tags.Remove("@screen");
        ClearAttachments();
        _editingMessageId = "";
        _editBanner.Visibility = Visibility.Collapsed;
        _streamId = stream.StreamId;
        _chatStreams[stream.ChatId] = stream.StreamId;
        _chatId = stream.ChatId;
        ReloadChats();
        LoadChat();
    }

    // The send key follows Settings › AI: Enter (Shift+Enter breaks the line), or Ctrl+Enter when Enter breaks it.
    // While the suggestions show, the arrows move in them and Enter or Tab picks one.
    private void OnPromptKey(object sender, KeyRoutedEventArgs e)
    {
        if (_suggest.IsOpen && _suggestionActions.Count > 0)
        {
            switch (e.Key)
            {
                case VirtualKey.Down or VirtualKey.Up:
                    e.Handled = true;
                    var step = e.Key == VirtualKey.Down ? 1 : -1;
                    _suggestions.SelectedIndex = (_suggestions.SelectedIndex + step + _suggestionActions.Count) % _suggestionActions.Count;
                    return;
                case VirtualKey.Enter or VirtualKey.Tab:
                    e.Handled = true;
                    PickSuggestion(Math.Max(0, _suggestions.SelectedIndex));
                    return;
                case VirtualKey.Escape:
                    e.Handled = true;
                    _suggest.Hide();
                    return;
            }
        }
        if (e.Key != VirtualKey.Enter || _isComposing || IsDown(VirtualKey.Shift))
        {
            return;
        }
        var control = IsDown(VirtualKey.Control);
        if (_ai.Current.Routing.ChatSendOnEnter ? !control : control)
        {
            e.Handled = true;
            Send();
        }
    }
}
