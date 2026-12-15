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
/// AI Chat window: a date-grouped, collapsible left rail (Pinned, Today, Yesterday, Previous 7 Days, Older) with
/// hover quick actions, a click-to-rename title, an opt-in Always on Top pin, right-aligned user bubbles and
/// cardless assistant replies whose Markdown grows in place while it streams (only the live reply changes on a
/// tick), hover actions on every message, collapsible tool-call pills, and the floating composer with
/// attachments, slash presets, <c>@</c> context, MCP tools and the model pill. The window keeps the id of the
/// stream it started, so an inline Quick AI answering at the same time never shows here. Every metric and brush
/// comes strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal sealed partial class AiChatWindow : Window
{
    private readonly AiController _ai;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly TextBlock _titleLabel;
    private readonly Button _titleButton;
    private readonly TextBox _titleEditor;
    private readonly StackPanel _chatActions = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly Button _pinButton;
    private readonly OverlappedPresenter? _presenter;
    private bool _editingTitle;
    private IReadOnlyList<AiChat> _chats = [];
    private AiChatDetail? _detail;
    private string _chatId = "";
    private string _provider = "";
    private string _model = "";
    private ulong _streamId;
    private readonly Dictionary<string, ulong> _chatStreams = new(StringComparer.Ordinal);
    private bool _isClosing;
    private bool _pinned;

    /// <summary>Raised when the Dictate button is pressed: the app starts Dictate to AI for this window.</summary>
    public event Action? DictateRequested;

    /// <summary>Raised to attach a screenshot before sending.</summary>
    public event Action<Action?>? CaptureRequested;

    /// <summary>The connected MCP servers the Tools pill offers; the app fills it from the MCP Hub.</summary>
    public Func<IReadOnlyList<string>> McpServers { get; set; } = () => [];

    public AiChatWindow(AiController ai, string? appearance)
    {
        _ai = ai;
        Title = "Flash AI Chat";
        _search = NotesLook.Field("flash.ai.chat.search", "Search chats", NotesLook.SearchHeight);
        _search.TextChanged += (_, _) => ReloadChats();
        _search.TabIndex = 1;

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

        _prompt = NotesLook.Field("flash.ai.chat.prompt", "Ask Flash AI anything… / for presets, @ for context", FlashTokens.Notes.QuickAddHeight);
        _prompt.AcceptsReturn = true;
        _prompt.TabIndex = 0;
        _prompt.TextWrapping = TextWrapping.Wrap;
        _prompt.PreviewKeyDown += OnPromptKey;
        _prompt.TextCompositionStarted += (_, _) => _isComposing = true;
        _prompt.TextCompositionEnded += (_, _) => _isComposing = false;

        _sendButton = Circle("flash.ai.chat.send", Symbol.Up, "Send");
        _sendButton.Click += (_, _) => SendOrStop();
        _archived = NotesLook.Pill("flash.ai.chat.show-archived", "Archived", () =>
        {
            _showArchived = !_showArchived;
            PaintArchived();
            ReloadChats();
        });
        PaintArchived();
        _pinButton = IconPill("flash.ai.chat.always-on-top", Symbol.Pin, "Keep on Top", () => SetPinned(!_pinned));
        _toolsButton = Pill("flash.ai.chat.tools", Symbol.Repair, "Tools", () => { });
        _toolsButton.Flyout = ToolsMenu();

        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Settings.Width, FlashTokens.Settings.Height, IsResizable: true, FlashTokens.Settings.Width, FlashTokens.Settings.Height));
        _presenter = AppWindow.Presenter as OverlappedPresenter;
        SetPinned(_ai.Current.Routing.ChatPinned);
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
        // Low priority: activation first puts the focus on the first tab stop (the search field).
        _ = DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => _ = _prompt.Focus(FocusState.Programmatic));
    }

    /// <summary>Puts a dictation in the composer and sends it.</summary>
    public void SendDictation(string text)
    {
        _prompt.Text = text;
        Send();
    }

    /// <summary>Starts a new chat with <paramref name="text"/> in the composer (Selection AI's Chat action).</summary>
    public void StartWith(string text)
    {
        ShowChat("");
        _prompt.Text = text;
        _prompt.SelectionStart = text.Length;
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

    private Grid BuildMain()
    {
        var main = new Grid();
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
        {
            main.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        _messagesScroll.Padding = new Thickness(FlashTokens.Space.L);
        _messagesScroll.Content = _messages;
        _messagesScroll.ViewChanged += (_, _) => _followTail =
            _messagesScroll.VerticalOffset >= _messagesScroll.ScrollableHeight - FlashTokens.Space.Xl;
        AutomationProperties.SetAutomationId(_messagesScroll, "flash.ai.chat.messages");
        AllowDropOn(main);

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

    // Opt-in only (Settings › AI or this pin): a chat kept above every window would cover the app being discussed.
    private void SetPinned(bool pinned)
    {
        _pinned = pinned;
        if (_presenter is not null)
        {
            _presenter.IsAlwaysOnTop = pinned;
        }
        NotesLook.Paint(_pinButton, pinned, "FlashBgElevatedBrush");
        _pinButton.Content = NotesLook.Face(pinned ? Symbol.UnPin : Symbol.Pin, null, pinned ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        var tip = pinned ? "Stop Keeping on Top" : "Keep on Top";
        AutomationProperties.SetName(_pinButton, tip);
        ToolTipService.SetToolTip(_pinButton, tip);
    }

    private void StartNewChat()
    {
        _chatId = "";
        _detail = null;
        _streamId = 0;
        CancelTitleEdit();
        CancelEdit();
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

    private void LoadChat()
    {
        _detail = _chatId.Length > 0 ? _ai.Chat(_chatId) : null;
        if (_detail is null)
        {
            _chatId = "";
        }
        var route = _ai.ChatRoute();
        _provider = _detail?.Chat.Provider is { Length: > 0 } p ? p : route.Provider;
        _model = _detail?.Chat.Model is { Length: > 0 } m ? m : route.Model;
        // Each chat keeps the stream it started, so leaving a chat mid-answer and coming back shows it still growing.
        _streamId = _chatStreams.GetValueOrDefault(_chatId);
        if (_streamId != 0 && _ai.StreamOf(_streamId).IsFinished)
        {
            _ = _chatStreams.Remove(_chatId);
            _streamId = 0;
        }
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
        RenderPicker();
        _chatActions.Children.Clear();
        _chatActions.Children.Add(_pinButton);
        if (_detail?.Chat is not { } chat)
        {
            return;
        }
        _chatActions.Children.Add(IconPill("flash.ai.chat.export", Symbol.Save, "Export Chat as Markdown", () => _ = ExportChatAsync()));
        _chatActions.Children.Add(IconPill("flash.ai.chat.rename", Symbol.Rename, "Rename Chat", BeginTitleEdit));
        _chatActions.Children.Add(IconPill("flash.ai.chat.pin", chat.Pinned ? Symbol.UnPin : Symbol.Favorite, chat.Pinned ? "Unpin Chat" : "Pin Chat in Sidebar", () =>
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

    private void RenderPicker() => _picker.Content = AiLook.ModelPill(_ai.Current, _provider, _model, (provider, model) =>
    {
        _provider = provider;
        _model = model;
        RenderPicker();
    }, "flash.ai.chat.model");

    private void OnStateChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (!_isClosing && IsShown)
        {
            ReloadChats();
            RenderPicker();
        }
    });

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
        else if (e.Key == VirtualKey.Escape && _ai.StreamOf(_streamId).IsActive)
        {
            e.Handled = true;
            _ai.Cancel(_streamId);
        }
        else if (e.Key == VirtualKey.Escape && _editingMessageId.Length > 0)
        {
            e.Handled = true;
            CancelEdit();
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
