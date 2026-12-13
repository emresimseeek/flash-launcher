using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.AI;

/// <summary>
/// AI Chat window: clean left rail with Pinned/Recent section headers and hover quick actions, click-to-rename
/// header title, right-aligned user bubbles + cardless full-width assistant Markdown replies with language-tagged
/// code cards, empty-state starter cards, and a floating bottom composer card with CLI/model selector.
/// Every metric and brush comes strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal sealed partial class AiChatWindow : Window
{
    private readonly AiController _ai;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly TextBox _search;
    private readonly Button _archived;
    private bool _showArchived;
    private readonly StackPanel _railRows = new() { Spacing = FlashTokens.Space.Xs };
    private readonly Button _titleButton;
    private readonly TextBlock _titleLabel;
    private readonly TextBox _titleEditor;
    private bool _editingTitle;
    private readonly ContentControl _picker = new() { IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly StackPanel _chatActions = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly StackPanel _messages = new() { Spacing = FlashTokens.Space.L };
    private readonly ScrollViewer _messagesScroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
    private readonly ContentControl _chips = new() { IsTabStop = false };
    private readonly TextBox _prompt;
    private readonly Button _sendButton;
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
    private readonly HashSet<string> _tags = new(StringComparer.Ordinal);
    private IReadOnlyList<AiChat> _chats = [];
    private AiChatDetail? _detail;
    private string _chatId = "";
    private string _provider = "";
    private string _model = "";
    private bool _isClosing;
    private bool _isComposing;

    /// <summary>Raised when the Dictate button is pressed: the app starts Dictate to AI for this window.</summary>
    public event Action? DictateRequested;

    /// <summary>Raised to attach a screenshot before sending.</summary>
    public event Action<Action?>? CaptureRequested;

    public AiChatWindow(AiController ai, string? appearance)
    {
        _ai = ai;
        Title = "Flash AI Chat";
        _search = NotesLook.Field("flash.ai.chat.search", "Search chats", NotesLook.SearchHeight);
        _search.TextChanged += (_, _) => ReloadChats();

        _titleLabel = NotesLook.Line("New Chat", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
        _titleButton = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Center,
            Content = _titleLabel,
        };
        AutomationProperties.SetAutomationId(_titleButton, "flash.ai.chat.title-btn");
        AutomationProperties.SetName(_titleButton, "Rename chat title");
        _titleButton.Click += (_, _) => BeginTitleEdit();

        _titleEditor = NotesLook.Field("flash.ai.chat.title", "Chat title", NotesLook.PillHeight);
        _titleEditor.Visibility = Visibility.Collapsed;
        _titleEditor.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                CommitTitleEdit();
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                CancelTitleEdit();
            }
        };
        _titleEditor.LostFocus += (_, _) => CommitTitleEdit();

        _prompt = NotesLook.Field("flash.ai.chat.prompt", "Ask Flash AI… type @ for context", FlashTokens.Notes.QuickAddHeight);
        _prompt.AcceptsReturn = true;
        _prompt.TextWrapping = TextWrapping.Wrap;
        _prompt.PreviewKeyDown += OnPromptKey;
        _prompt.TextCompositionStarted += (_, _) => _isComposing = true;
        _prompt.TextCompositionEnded += (_, _) => _isComposing = false;

        _sendButton = Pill("flash.ai.chat.send", Symbol.Send, "Send", SendOrStop);
        _archived = NotesLook.Pill("flash.ai.chat.show-archived", "Archived", () =>
        {
            _showArchived = !_showArchived;
            PaintArchived();
            ReloadChats();
        });
        PaintArchived();

        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Settings.Width, FlashTokens.Settings.Height, IsResizable: true, FlashTokens.Settings.Width, FlashTokens.Settings.Height));
        _root.PreviewKeyDown += OnWindowKey;
        _ai.StreamChanged += OnStreamChanged;
        _ai.Changed += OnStateChanged;
        AppWindow.Closing += OnClosing;
    }

    /// <summary>Shows the window on <paramref name="chatId"/> (null keeps open chat; empty starts a new one).</summary>
    public void ShowChat(string? chatId)
    {
        if (chatId is not null)
        {
            _chatId = chatId;
        }
        ReloadChats();
        LoadChat();
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
        _ = DispatcherQueue.TryEnqueue(() => _ = _prompt.Focus(FocusState.Programmatic));
    }

    /// <summary>Puts a dictation in the composer and sends it.</summary>
    public void SendDictation(string text)
    {
        _prompt.Text = text;
        Send();
    }

    /// <summary>Hides the window for a screenshot.</summary>
    public void HideForCapture() => AppWindow.Hide();

    /// <summary>Shows the window again after a screenshot.</summary>
    public void ShowAfterCapture()
    {
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
        RenderChips();
    }

    /// <summary>Whether the window is on screen.</summary>
    public bool IsShown => AppWindow.IsVisible;

    /// <summary>Applies the appearance setting.</summary>
    public void ApplyAppearance(string? appearance) => WindowGlue.ApplyAppearance(_root, appearance);

    /// <summary>Closes the window for good (shutdown).</summary>
    public void ForceClose()
    {
        _isClosing = true;
        _ai.StreamChanged -= OnStreamChanged;
        _ai.Changed -= OnStateChanged;
        Close();
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        AutomationProperties.SetAutomationId(_root, "flash.ai.chat");
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Ai.SidebarWidth) });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var sidebar = BuildSidebar();
        var line = NotesLook.Hairline(isVertical: true);
        var main = BuildMain();
        Grid.SetColumn(line, 1);
        Grid.SetColumn(main, 2);
        _root.Children.Add(sidebar);
        _root.Children.Add(line);
        _root.Children.Add(main);
        return _root;
    }

    private Grid BuildSidebar()
    {
        var side = new Grid
        {
            Background = NotesLook.Brush("FlashBgSidebarBrush"),
            Padding = new Thickness(FlashTokens.Space.S),
            RowSpacing = FlashTokens.Space.S,
        };
        foreach (var height in new[] { new GridLength(FlashTokens.Notes.ToolbarHeight), GridLength.Auto, new GridLength(1, GridUnitType.Star) })
        {
            side.RowDefinitions.Add(new RowDefinition { Height = height });
        }

        var newChat = Pill("flash.ai.chat.new", Symbol.Add, "New Chat", StartNewChat);
        var top = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _drag.Background = NotesLook.Brush("FlashBgSidebarBrush");
        Grid.SetColumn(newChat, 0);
        Grid.SetColumn(_drag, 1);
        Grid.SetColumn(_archived, 2);
        top.Children.Add(newChat);
        top.Children.Add(_drag);
        top.Children.Add(_archived);

        var railScroll = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = _railRows,
        };
        AutomationProperties.SetAutomationId(_railRows, "flash.ai.chat.list");

        UIElement[] rows = [top, _search, railScroll];
        for (var i = 0; i < rows.Length; i++)
        {
            Grid.SetRow((FrameworkElement)rows[i], i);
            side.Children.Add(rows[i]);
        }
        return side;
    }

    private Grid BuildMain()
    {
        var main = new Grid();
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
        {
            main.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        _messagesScroll.Padding = new Thickness(FlashTokens.Space.L);
        _messagesScroll.Content = _messages;
        AutomationProperties.SetAutomationId(_messagesScroll, "flash.ai.chat.messages");

        FrameworkElement[] rows = [BuildToolbar(), NotesLook.Hairline(isVertical: false), _messagesScroll, BuildComposerCard()];
        for (var i = 0; i < rows.Length; i++)
        {
            Grid.SetRow(rows[i], i);
            main.Children.Add(rows[i]);
        }
        return main;
    }

    private Grid BuildToolbar()
    {
        var bar = new Grid
        {
            Height = FlashTokens.Notes.ToolbarHeight,
            Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0),
            ColumnSpacing = FlashTokens.Space.S,
            Background = NotesLook.Brush("FlashBgWindowBrush"),
        };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var titleHost = new Grid { VerticalAlignment = VerticalAlignment.Center };
        titleHost.Children.Add(_titleButton);
        titleHost.Children.Add(_titleEditor);

        Grid.SetColumn(titleHost, 0);
        Grid.SetColumn(_chatActions, 1);
        bar.Children.Add(titleHost);
        bar.Children.Add(_chatActions);

        _root.Loaded += (_, _) =>
        {
            var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
            bar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M + (AppWindow.TitleBar.RightInset / scale), 0);
        };
        return bar;
    }

    private Border BuildComposerCard()
    {
        var inner = new StackPanel { Spacing = FlashTokens.Space.S };
        inner.Children.Add(_chips);
        inner.Children.Add(_prompt);

        var bottomBar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bottomBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var dictate = IconPill("flash.ai.chat.dictate", Symbol.Microphone, "Dictate", () => DictateRequested?.Invoke());
        _status.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_picker, 0);
        Grid.SetColumn(_status, 1);
        Grid.SetColumn(dictate, 2);
        Grid.SetColumn(_sendButton, 3);
        bottomBar.Children.Add(_picker);
        bottomBar.Children.Add(_status);
        bottomBar.Children.Add(dictate);
        bottomBar.Children.Add(_sendButton);

        inner.Children.Add(bottomBar);

        var card = new Border
        {
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            CornerRadius = new CornerRadius(FlashTokens.Ai.ComposerRadius),
            Padding = new Thickness(FlashTokens.Space.M),
            Child = inner,
        };
        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.M),
            Child = card,
        };
    }

    private void StartNewChat()
    {
        _chatId = "";
        _detail = null;
        CancelTitleEdit();
        ReloadChats();
        LoadChat();
        _ = _prompt.Focus(FocusState.Programmatic);
    }

    private static Button Pill(string automationId, Symbol symbol, string title, Action click)
    {
        var button = NotesLook.Pill(automationId, title, click);
        button.Content = NotesLook.Face(symbol, title, "FlashTextSecondaryBrush");
        NotesLook.Paint(button, isActive: false, "FlashFillControlBrush");
        return button;
    }

    private static Button IconPill(string automationId, Symbol symbol, string tip, Action click)
    {
        var button = NotesLook.Pill(automationId, tip, click);
        button.Content = NotesLook.Face(symbol, null, "FlashTextSecondaryBrush");
        NotesLook.Paint(button, isActive: false, "FlashBgElevatedBrush");
        return button;
    }

    private void ReloadChats()
    {
        if (_isClosing)
        {
            return;
        }
        _chats = _ai.Chats(_showArchived, _search.Text);
        _railRows.Children.Clear();
        var pinned = _chats.Where(c => c.Pinned).ToList();
        var recent = _chats.Where(c => !c.Pinned).ToList();
        if (pinned.Count > 0)
        {
            _railRows.Children.Add(SectionHeader("Pinned"));
            foreach (var chat in pinned)
            {
                _railRows.Children.Add(BuildChatRow(chat));
            }
        }
        if (recent.Count > 0)
        {
            _railRows.Children.Add(SectionHeader(_showArchived ? "All Chats" : "Recent"));
            foreach (var chat in recent)
            {
                _railRows.Children.Add(BuildChatRow(chat));
            }
        }
        if (_chats.Count == 0)
        {
            _railRows.Children.Add(NotesLook.Line("No chats yet.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        }
    }

    private static TextBlock SectionHeader(string label)
    {
        var header = NotesLook.Line(label.ToUpperInvariant(), "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        header.Margin = new Thickness(FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.Xs);
        return header;
    }

    private Border BuildChatRow(AiChat chat)
    {
        var selected = string.Equals(chat.Id, _chatId, StringComparison.Ordinal);
        var restingBg = NotesLook.Brush(selected ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush");
        var hoverBg = NotesLook.Brush("FlashFillHoverBrush");

        var grid = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var textStack = new StackPanel { Spacing = 0 };
        var titleRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        if (chat.Pinned)
        {
            titleRow.Children.Add(new Viewbox
            {
                Width = FlashTokens.Icon.Semantic.TelemetrySize,
                Height = FlashTokens.Icon.Semantic.TelemetrySize,
                VerticalAlignment = VerticalAlignment.Center,
                Child = new SymbolIcon { Symbol = Symbol.Pin, Foreground = NotesLook.Brush("FlashAccentTextBrush") },
            });
        }
        titleRow.Children.Add(NotesLook.Line(
            chat.Title,
            selected ? "SettingsBodyMedium" : "SettingsBody",
            FlashTokens.Font.Size.Footer,
            chat.Archived ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush"));
        textStack.Children.Add(titleRow);
        textStack.Children.Add(NotesLook.Line(Caption(chat), "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));

        var selectBtn = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = textStack,
        };
        selectBtn.Click += (_, _) =>
        {
            _chatId = chat.Id;
            ReloadChats();
            LoadChat();
        };
        Grid.SetColumn(selectBtn, 0);
        grid.Children.Add(selectBtn);

        var actions = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        actions.Children.Add(IconPill($"flash.ai.chat.row.pin.{chat.Id}", chat.Pinned ? Symbol.UnPin : Symbol.Pin, chat.Pinned ? "Unpin Chat" : "Pin Chat", () =>
        {
            _ = _ai.PinChat(chat.Id, !chat.Pinned);
            ReloadChats();
            if (_chatId == chat.Id)
            {
                LoadChat();
            }
        }));
        actions.Children.Add(IconPill($"flash.ai.chat.row.del.{chat.Id}", Symbol.Delete, "Delete Chat", () =>
        {
            if (_ai.DeleteChat(chat.Id))
            {
                if (_chatId == chat.Id)
                {
                    _chatId = "";
                }
                ReloadChats();
                LoadChat();
            }
        }));
        Grid.SetColumn(actions, 1);
        grid.Children.Add(actions);

        var row = new Border
        {
            Background = restingBg,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = grid,
        };
        row.PointerEntered += (_, _) =>
        {
            if (!selected)
            {
                row.Background = hoverBg;
            }
            actions.Visibility = Visibility.Visible;
        };
        row.PointerExited += (_, _) =>
        {
            row.Background = restingBg;
            actions.Visibility = Visibility.Collapsed;
        };
        return row;
    }

    private void PaintArchived()
    {
        _archived.Content = NotesLook.Face(Symbol.Library, null, _showArchived ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_archived, _showArchived, "FlashFillControlBrush");
    }

    private static string Caption(AiChat chat)
    {
        var provider = AiValues.IsCliProvider(chat.Provider) ? AiValues.CliDisplayName(chat.Provider) : chat.Model;
        return chat.Archived ? $"{provider} · Archived" : provider;
    }

    private void LoadChat()
    {
        _detail = _chatId.Length > 0 ? _ai.Chat(_chatId) : null;
        if (_detail is null)
        {
            _chatId = "";
        }
        var state = _ai.Current;
        _provider = _detail?.Chat.Provider ?? state.DefaultProvider;
        _model = _detail?.Chat.Model ?? state.DefaultModel;
        var title = _detail?.Chat.Title ?? "New Chat";
        _titleLabel.Text = title;
        _titleEditor.Text = title;
        CancelTitleEdit();
        RenderToolbar();
        RenderChips();
        RenderMessages();
    }

    private void BeginTitleEdit()
    {
        if (_detail?.Chat is null)
        {
            return;
        }
        _editingTitle = true;
        _titleEditor.Text = _detail.Chat.Title;
        _titleButton.Visibility = Visibility.Collapsed;
        _titleEditor.Visibility = Visibility.Visible;
        _ = _titleEditor.Focus(FocusState.Programmatic);
        _titleEditor.SelectAll();
    }

    private void CommitTitleEdit()
    {
        if (!_editingTitle)
        {
            return;
        }
        _editingTitle = false;
        _titleEditor.Visibility = Visibility.Collapsed;
        _titleButton.Visibility = Visibility.Visible;
        if (_detail?.Chat is { } chat && _titleEditor.Text.Trim().Length > 0 && _titleEditor.Text.Trim() != chat.Title)
        {
            _ = _ai.RenameChat(chat.Id, _titleEditor.Text);
            ReloadChats();
            LoadChat();
        }
    }

    private void CancelTitleEdit()
    {
        _editingTitle = false;
        _titleEditor.Visibility = Visibility.Collapsed;
        _titleButton.Visibility = Visibility.Visible;
    }

    private void RenderToolbar()
    {
        _picker.Content = AiLook.ModelPicker(_ai.Current, _provider, _model, (provider, model) =>
        {
            _provider = provider;
            _model = model;
        }, "flash.ai.chat.model");
        _chatActions.Children.Clear();
        if (_detail?.Chat is not { } chat)
        {
            return;
        }
        _chatActions.Children.Add(IconPill("flash.ai.chat.rename", Symbol.Rename, "Rename Chat", BeginTitleEdit));
        _chatActions.Children.Add(IconPill("flash.ai.chat.pin", chat.Pinned ? Symbol.UnPin : Symbol.Pin, chat.Pinned ? "Unpin Chat" : "Pin Chat", () =>
        {
            _ = _ai.PinChat(chat.Id, !chat.Pinned);
            ReloadChats();
            LoadChat();
        }));
        _chatActions.Children.Add(IconPill("flash.ai.chat.archive", Symbol.Library, chat.Archived ? "Restore Chat" : "Archive Chat", () =>
        {
            _ = _ai.ArchiveChat(chat.Id, !chat.Archived);
            ReloadChats();
            LoadChat();
        }));
        _chatActions.Children.Add(IconPill("flash.ai.chat.delete", Symbol.Delete, "Delete Chat", () =>
        {
            if (_ai.DeleteChat(chat.Id))
            {
                _chatId = "";
                ReloadChats();
                LoadChat();
            }
        }));
    }

    private void RenderChips()
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        row.Children.Add(AiLook.Chips(_tags, OnChip, "flash.ai.chat"));
        if (_ai.PendingImage is not null)
        {
            row.Children.Add(AiLook.MicroPill("Screen attached", "FlashBadgeAccentBgBrush", "FlashBadgeAccentFgBrush"));
        }
        _chips.Content = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = row,
        };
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

    private void RenderMessages()
    {
        _messages.Children.Clear();
        var messages = _detail?.Messages ?? [];
        var stream = _ai.Stream;
        var live = stream.Mode == "chat" && stream.ChatId.Length > 0 && stream.ChatId == _chatId && !stream.IsFinished;
        if (messages.Count == 0 && !live)
        {
            _messages.Children.Add(AiLook.EmptyStarterCards((starterPrompt, tag) =>
            {
                if (!string.IsNullOrWhiteSpace(tag))
                {
                    _ = _tags.Add(tag);
                    RenderChips();
                }
                _prompt.Text = starterPrompt;
                Send();
            }));
        }
        for (var i = 0; i < messages.Count; i++)
        {
            var msg = messages[i];
            var id = $"flash.ai.chat.message.{i}";
            _messages.Children.Add(msg.IsUser
                ? AiLook.UserBubble(msg.Content, msg.ContextTags, id)
                : AiLook.AssistantReply(msg.Content, msg.Model, isStreaming: false, code => _ai.Copy(code), () => _ai.Copy(msg.Content), id));
        }
        if (live)
        {
            if (stream.ToolEvents.Count > 0)
            {
                _messages.Children.Add(AiToolApprovalCard.BuildEvents(stream.ToolEvents, "flash.ai.chat.tool-events"));
            }
            if (stream.IsAwaitingToolApproval && stream.PendingToolCalls.Count > 0)
            {
                _messages.Children.Add(AiToolApprovalCard.BuildPending(
                    stream.StreamId,
                    stream.PendingToolCalls,
                    (sid, cid, allow) => _ = _ai.ApproveToolCall(sid, cid, allow),
                    "flash.ai.chat.approval"));
            }
            var liveLabel = AiValues.IsCliProvider(stream.Provider)
                ? AiValues.CliDisplayName(stream.Provider)
                : stream.Model;
            _messages.Children.Add(AiLook.AssistantReply(
                stream.Text,
                liveLabel,
                isStreaming: true,
                code => _ai.Copy(code),
                () => _ai.Copy(stream.Text),
                "flash.ai.chat.message.live"));
        }
        _sendButton.Content = NotesLook.Face(live ? Symbol.Stop : Symbol.Send, live ? "Stop" : "Send", live ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        _status.Text = live || (stream.Mode == "chat" && stream.ChatId == _chatId && stream.Status == AiValues.StatusError)
            ? AiValues.StatusLine(stream)
            : "";
        _ = DispatcherQueue.TryEnqueue(() => _messagesScroll.ChangeView(null, _messagesScroll.ScrollableHeight, null, disableAnimation: true));
    }

    private void SendOrStop()
    {
        var stream = _ai.Stream;
        if (stream.Mode == "chat" && stream.IsActive && stream.ChatId == _chatId)
        {
            _ai.Cancel();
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
        if (_ai.NeedsScreen(prompt, [.. _tags]) && CaptureRequested is { } capture)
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
        if (_ai.SendChat(_chatId, new AiAsk { Prompt = prompt, Provider = _provider, Model = _model, ContextTags = [.. _tags] }) is not { } stream)
        {
            return;
        }
        _prompt.Text = "";
        _ = _tags.Remove("@screen");
        _chatId = stream.ChatId;
        ReloadChats();
        LoadChat();
    }

    private void OnStreamChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (_isClosing || _ai.Stream.Mode != "chat" || _ai.Stream.ChatId != _chatId)
        {
            return;
        }
        if (_ai.Stream.IsFinished)
        {
            _detail = _ai.Chat(_chatId);
        }
        RenderMessages();
    });

    private void OnStateChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (!_isClosing && IsShown)
        {
            ReloadChats();
        }
    });

    private void OnPromptKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter && !_isComposing && !IsDown(VirtualKey.Shift))
        {
            e.Handled = true;
            Send();
        }
    }

    private void OnWindowKey(object sender, KeyRoutedEventArgs e)
    {
        var control = IsDown(VirtualKey.Control);
        if (e.Key == VirtualKey.N && control)
        {
            e.Handled = true;
            StartNewChat();
        }
        else if (e.Key == VirtualKey.F && control)
        {
            e.Handled = true;
            _ = _search.Focus(FocusState.Programmatic);
        }
        else if (e.Key == VirtualKey.Escape && _ai.Stream is { Mode: "chat", IsActive: true })
        {
            e.Handled = true;
            _ai.Cancel();
        }
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isClosing)
        {
            return;
        }
        args.Cancel = true;
        sender.Hide();
    }
}
