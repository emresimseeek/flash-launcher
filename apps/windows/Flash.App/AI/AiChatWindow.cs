using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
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
/// AI Chat, a floating window built in code: a sidebar with search, New Chat, the archived switch and the chats
/// (pinned first), and the open chat with its model picker, Rename, Pin, Archive and Delete, the messages drawn as
/// Markdown with a copy button on each code block, the <c>@context</c> chips and a composer with Dictate. The
/// answer streams into the last bubble. Every look comes from the tokens.
/// </summary>
internal sealed partial class AiChatWindow : Window
{
    private readonly AiController _ai;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly TextBox _search;
    private readonly Button _archived;
    private bool _showArchived;
    private readonly ListView _list = new() { SelectionMode = ListViewSelectionMode.Single };
    private readonly TextBox _title;
    private readonly ContentControl _picker = new() { IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly StackPanel _chatActions = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly StackPanel _messages = new() { Spacing = FlashTokens.Space.M };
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
    private bool _isRendering;
    private bool _isClosing;
    private bool _isComposing;

    /// <summary>Raised when the Dictate button is pressed: the app starts Dictate to AI for this window.</summary>
    public event Action? DictateRequested;

    /// <summary>Raised to attach a screenshot: the app hides the windows, captures, shows them again and then runs
    /// the continuation (the request that waited for it), if any.</summary>
    public event Action<Action?>? CaptureRequested;

    public AiChatWindow(AiController ai, string? appearance)
    {
        _ai = ai;
        Title = "Flash AI Chat";
        _search = NotesLook.Field("flash.ai.chat.search", "Search chats", NotesLook.SearchHeight);
        _search.TextChanged += (_, _) => ReloadChats();
        _title = NotesLook.Field("flash.ai.chat.title", "Chat title", NotesLook.PillHeight);
        _title.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                Rename();
            }
        };
        _prompt = NotesLook.Field("flash.ai.chat.prompt", "Message… type @ for context", FlashTokens.Notes.QuickAddHeight);
        _prompt.AcceptsReturn = true;
        _prompt.TextWrapping = TextWrapping.Wrap;
        _prompt.PreviewKeyDown += OnPromptKey;
        // An input method's Enter commits the text being composed; it never sends the prompt.
        _prompt.TextCompositionStarted += (_, _) => _isComposing = true;
        _prompt.TextCompositionEnded += (_, _) => _isComposing = false;
        _sendButton = Pill("flash.ai.chat.send", Symbol.Send, "Send", SendOrStop);
        _archived = NotesLook.Pill("flash.ai.chat.show-archived", "Show Archived", () =>
        {
            _showArchived = !_showArchived;
            PaintArchived();
            ReloadChats();
        });
        _archived.HorizontalAlignment = HorizontalAlignment.Left;
        PaintArchived();
        _list.SelectionChanged += (_, _) => PickChat();
        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Settings.Width, FlashTokens.Settings.Height, IsResizable: true, FlashTokens.Settings.Width, FlashTokens.Settings.Height));
        _root.PreviewKeyDown += OnWindowKey;
        _ai.StreamChanged += OnStreamChanged;
        _ai.Changed += OnStateChanged;
        AppWindow.Closing += OnClosing;
    }

    /// <summary>Shows the window on <paramref name="chatId"/> (null keeps the open chat; empty starts a new one).</summary>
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
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Settings.SidebarWidth) });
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
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
            Padding = new Thickness(FlashTokens.Space.S),
            RowSpacing = FlashTokens.Space.S,
        };
        foreach (var height in new[] { new GridLength(FlashTokens.Notes.ToolbarHeight), GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star) })
        {
            side.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        var newChat = Pill("flash.ai.chat.new", Symbol.Add, "New Chat", () =>
        {
            _chatId = "";
            _detail = null;
            _list.SelectedIndex = -1;
            LoadChat();
            _ = _prompt.Focus(FocusState.Programmatic);
        });
        newChat.HorizontalAlignment = HorizontalAlignment.Left;
        AutomationProperties.SetAutomationId(_list, "flash.ai.chat.list");
        var top = new Grid { ColumnSpacing = FlashTokens.Space.S };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _drag.Background = NotesLook.Brush("FlashBgElevatedBrush");
        Grid.SetColumn(_drag, 1);
        top.Children.Add(newChat);
        top.Children.Add(_drag);
        UIElement[] rows = [top, _search, _archived, _list];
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
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
        {
            main.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        _messagesScroll.Padding = new Thickness(FlashTokens.Space.L);
        _messagesScroll.Content = _messages;
        AutomationProperties.SetAutomationId(_messagesScroll, "flash.ai.chat.messages");
        var chipRow = new Border { Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, 0), Child = _chips };
        FrameworkElement[] rows = [BuildToolbar(), NotesLook.Hairline(isVertical: false), _messagesScroll, NotesLook.Hairline(isVertical: false), chipRow, BuildComposer()];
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
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
        };
        foreach (var width in new[] { new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        UIElement[] parts = [_title, _picker, _chatActions];
        for (var i = 0; i < parts.Length; i++)
        {
            Grid.SetColumn((FrameworkElement)parts[i], i);
            bar.Children.Add(parts[i]);
        }
        _root.Loaded += (_, _) =>
        {
            var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
            bar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M + (AppWindow.TitleBar.RightInset / scale), 0);
        };
        return bar;
    }

    private Grid BuildComposer()
    {
        var composer = new Grid
        {
            Padding = new Thickness(FlashTokens.Space.M),
            ColumnSpacing = FlashTokens.Space.S,
            RowSpacing = FlashTokens.Space.Xs,
        };
        composer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        composer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        composer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        composer.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        composer.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var dictate = Pill("flash.ai.chat.dictate", Symbol.Microphone, "Dictate", () => DictateRequested?.Invoke());
        dictate.VerticalAlignment = _sendButton.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(dictate, 1);
        Grid.SetColumn(_sendButton, 2);
        Grid.SetRow(_status, 1);
        Grid.SetColumnSpan(_status, 3);
        composer.Children.Add(_prompt);
        composer.Children.Add(dictate);
        composer.Children.Add(_sendButton);
        composer.Children.Add(_status);
        return composer;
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
        _isRendering = true;
        _list.Items.Clear();
        var selected = -1;
        for (var i = 0; i < _chats.Count; i++)
        {
            var chat = _chats[i];
            var cell = new StackPanel { Spacing = 0, Padding = new Thickness(FlashTokens.Space.Xs) };
            cell.Children.Add(NotesLook.Line(chat.Title, "SettingsBody", FlashTokens.Font.Size.Footer, chat.Archived ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush"));
            cell.Children.Add(NotesLook.Line(Caption(chat), "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            _list.Items.Add(new ListViewItem { Content = cell, Style = SettingsUi.StyleOf("SettingsListItem") });
            if (chat.Id == _chatId)
            {
                selected = i;
            }
        }
        _list.SelectedIndex = selected;
        _isRendering = false;
    }

    private void PaintArchived()
    {
        _archived.Content = NotesLook.Face(Symbol.Library, "Show Archived", _showArchived ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_archived, _showArchived, "FlashFillControlBrush");
    }

    private static string Caption(AiChat chat) =>
        chat.Archived ? $"{chat.Model} · Archived" : chat.Pinned ? $"{chat.Model} · Pinned" : chat.Model;

    private void PickChat()
    {
        if (_isRendering || _list.SelectedIndex < 0 || _list.SelectedIndex >= _chats.Count)
        {
            return;
        }
        _chatId = _chats[_list.SelectedIndex].Id;
        LoadChat();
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
        _title.Text = _detail?.Chat.Title ?? "New Chat";
        RenderToolbar();
        RenderChips();
        RenderMessages();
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
            _title.IsEnabled = false;
            return;
        }
        _title.IsEnabled = true;
        _chatActions.Children.Add(IconPill("flash.ai.chat.rename", Symbol.Rename, "Rename Chat", Rename));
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

    private void Rename()
    {
        if (_detail?.Chat is { } chat && _title.Text.Trim().Length > 0 && _title.Text.Trim() != chat.Title)
        {
            _ = _ai.RenameChat(chat.Id, _title.Text);
            ReloadChats();
            LoadChat();
        }
    }

    private void RenderChips()
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        row.Children.Add(AiLook.Chips(_tags, OnChip, "flash.ai.chat"));
        if (_ai.PendingImage is not null)
        {
            row.Children.Add(NotesLook.Line("Screen attached", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush"));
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
            _messages.Children.Add(AiLook.Wrapped("Start a conversation. Type @ to add your clipboard, selection, notes, calendar, files, screen, mcp or browser.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextTertiaryBrush"));
        }
        for (var i = 0; i < messages.Count; i++)
        {
            _messages.Children.Add(MessageView(messages[i].Content, messages[i].IsUser, $"flash.ai.chat.message.{i}"));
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
            var liveText = stream.Text.Length > 0
                ? stream.Text
                : stream.IsAwaitingToolApproval ? "Waiting for MCP tool approval…" : "Thinking…";
            _messages.Children.Add(MessageView(liveText, isUser: false, "flash.ai.chat.message.live"));
        }
        _sendButton.Content = NotesLook.Face(live ? Symbol.Stop : Symbol.Send, live ? "Stop" : "Send", "FlashTextSecondaryBrush");
        _status.Text = live || (stream.Mode == "chat" && stream.ChatId == _chatId && stream.Status == AiValues.StatusError)
            ? AiValues.StatusLine(stream)
            : "";
        _ = DispatcherQueue.TryEnqueue(() => _messagesScroll.ChangeView(null, _messagesScroll.ScrollableHeight, null, disableAnimation: true));
    }

    private UIElement MessageView(string text, bool isUser, string automationId)
    {
        var content = new StackPanel { Spacing = FlashTokens.Space.Xs };
        content.Children.Add(isUser
            ? AiLook.Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush")
            : AiLook.Markdown(text, code => _ai.Copy(code), automationId));
        if (!isUser)
        {
            var copy = IconPill(automationId + ".copy", Symbol.Copy, "Copy Response", () => _ai.Copy(text));
            copy.HorizontalAlignment = HorizontalAlignment.Right;
            content.Children.Add(copy);
        }
        var bubble = AiLook.Bubble(content, isUser);
        AutomationProperties.SetAutomationId(bubble, automationId);
        return bubble;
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
        // The finished turn is saved by the core; it is read back so the bubble is the stored message.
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
            _chatId = "";
            LoadChat();
            _ = _prompt.Focus(FocusState.Programmatic);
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

    // A close hides the window: the open chat and the draft are there when it opens again.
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
