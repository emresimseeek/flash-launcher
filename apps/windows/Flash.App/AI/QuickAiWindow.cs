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
/// Quick AI, a floating window built in code: a prompt with the <c>@context</c> chips and the model picker, the
/// answer streaming in as Markdown (each code block with its own copy button), and Stop, Copy Response, Paste
/// Response and Continue in Chat. A side list shows the Quick AI history or the AI Commands (a command that takes
/// an {argument} asks for it first). Enter asks, Ctrl+Enter continues in chat, Ctrl+K and Ctrl+Y open the lists,
/// Shift+Enter breaks the line, Esc stops an answer or hides the window. Every look comes from the tokens.
/// </summary>
internal sealed partial class QuickAiWindow : Window
{
    private readonly AiController _ai;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly TextBox _prompt;
    private readonly ContentControl _picker = new() { IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly ContentControl _chips = new() { IsTabStop = false };
    private readonly ContentControl _answer = new() { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private readonly ScrollViewer _answerScroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
    private readonly ListView _side = new() { SelectionMode = ListViewSelectionMode.Single };
    private readonly Border _sidePane = new();
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
    private readonly Button _historyButton;
    private readonly Button _commandsButton;
    private readonly Button _stopButton;
    private readonly Button _copyButton;
    private readonly Button _pasteButton;
    private readonly Button _chatButton;
    private readonly HashSet<string> _tags = new(StringComparer.Ordinal);
    private IReadOnlyList<AiQuickHistoryItem> _history = [];
    private IReadOnlyList<AiCommand> _commands = [];
    private SidePane _sideShown = SidePane.None;
    private string _provider = "";
    private string _model = "";
    private string? _shownHistory;
    private ulong _streamId;
    private AiLook.LiveReply? _reply;
    private ulong _replyStream;
    private AiCommand? _argumentCommand;
    private bool _isClosing;
    private bool _isComposing;

    private enum SidePane
    {
        None,
        History,
        Commands,
    }

    /// <summary>Raised with the id of the chat the answer moved into.</summary>
    public event Action<string>? ContinueInChat;

    /// <summary>Raised to attach a screenshot: the app hides the windows, captures, shows them again and then runs
    /// the continuation (the request that waited for it), if any.</summary>
    public event Action<Action?>? CaptureRequested;

    public QuickAiWindow(AiController ai, string? appearance)
    {
        _ai = ai;
        Title = "Flash Quick AI";
        _prompt = NotesLook.Field("flash.ai.quick.prompt", "Ask anything… type @ for context", FlashTokens.Notes.QuickAddHeight);
        _prompt.TabIndex = 0;
        _prompt.AcceptsReturn = true;
        _prompt.TextWrapping = TextWrapping.Wrap;
        _prompt.PreviewKeyDown += OnPromptKey;
        // An input method's Enter commits the text being composed; it never sends the prompt.
        _prompt.TextCompositionStarted += (_, _) => _isComposing = true;
        _prompt.TextCompositionEnded += (_, _) => _isComposing = false;
        _historyButton = NotesLook.Pill("flash.ai.quick.history", "Quick AI History", () => ToggleSide(SidePane.History));
        _commandsButton = NotesLook.Pill("flash.ai.quick.commands", "AI Commands", () => ToggleSide(SidePane.Commands));
        _stopButton = ActionButton("flash.ai.quick.stop", Symbol.Stop, "Esc Stop", () => _ai.Cancel(_streamId));
        _copyButton = ActionButton("flash.ai.quick.copy", Symbol.Copy, "Copy Response", () => _ai.Copy(ShownText()));
        _pasteButton = ActionButton("flash.ai.quick.paste", Symbol.Paste, "Paste Response", PasteAnswer);
        _chatButton = ActionButton("flash.ai.quick.continue", Symbol.Message, "Continue in Chat", Promote);
        _side.SelectionChanged += (_, _) => PickSide();
        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Launcher.Width, FlashTokens.Settings.Height, IsResizable: true, FlashTokens.Launcher.Width, FlashTokens.Settings.Height));
        _root.PreviewKeyDown += OnWindowKey;
        _ai.StreamChanged += OnStreamChanged;
        _ai.Changed += OnStateChanged;
        AppWindow.Closing += OnClosing;
        RenderAll();
    }

    /// <summary>Shows the window with <paramref name="prompt"/> typed (null keeps what is there) and the keyboard in
    /// the prompt.</summary>
    public void ShowWith(string? prompt)
    {
        if (prompt is not null)
        {
            _prompt.Text = prompt;
            _prompt.SelectionStart = prompt.Length;
        }
        _shownHistory = null;
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
        RenderAll();
        _ = DispatcherQueue.TryEnqueue(() => _ = _prompt.Focus(FocusState.Programmatic));
    }

    /// <summary>Shows the window with <paramref name="contextTag"/> pre-selected and optional <paramref name="prompt"/>.</summary>
    public void ShowWithContext(string contextTag, string? prompt = null)
    {
        if (!string.IsNullOrWhiteSpace(contextTag))
        {
            _ = _tags.Add(contextTag.Trim());
        }
        ShowWith(prompt);
    }

    /// <summary>Shows the window on a stream started elsewhere (a launcher AI command over the selection).</summary>
    public void ShowStream(ulong streamId)
    {
        _streamId = streamId;
        _argumentCommand = null;
        _replyStream = ulong.MaxValue;
        ShowWith(null);
    }

    /// <summary>Shows the window with the AI Commands listed beside the answer.</summary>
    public void ShowCommands()
    {
        ShowWith(null);
        if (_sideShown != SidePane.Commands)
        {
            ToggleSide(SidePane.Commands);
        }
    }

    /// <summary>Shows the window and asks <paramref name="prompt"/> at once (Tab from the launcher, Dictate to AI).</summary>
    public void Ask(string prompt)
    {
        ShowWith(prompt);
        Submit();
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
        Unhook();
        Close();
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        AutomationProperties.SetAutomationId(_root, "flash.ai.quick");
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            _root.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        Place(BuildToolbar(), 0);
        Place(NotesLook.Hairline(isVertical: false), 1);
        Place(BuildPrompt(), 2);
        Place(BuildChipRow(), 3);
        Place(BuildBody(), 4);
        Place(NotesLook.Hairline(isVertical: false), 5);
        Place(BuildFooter(), 6);
        return _root;
    }

    private void Place(FrameworkElement part, int row)
    {
        Grid.SetRow(part, row);
        _root.Children.Add(part);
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
        foreach (var width in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        _drag.Background = NotesLook.Brush("FlashBgElevatedBrush");
        var title = NotesLook.Line("Quick AI", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush");
        FrameworkElement[] parts = [title, _drag, _picker, _commandsButton, _historyButton];
        for (var i = 0; i < parts.Length; i++)
        {
            if (parts[i] != _drag)
            {
                parts[i].VerticalAlignment = VerticalAlignment.Center;
            }
            Grid.SetColumn(parts[i], i);
            bar.Children.Add(parts[i]);
        }
        // The caption buttons sit over the top right corner; the toolbar ends where they begin.
        _root.Loaded += (_, _) =>
        {
            var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
            bar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M + (AppWindow.TitleBar.RightInset / scale), 0);
        };
        return bar;
    }

    private Grid BuildPrompt()
    {
        var row = new Grid { Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.M, FlashTokens.Space.M, FlashTokens.Space.S), ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var ask = ActionButton("flash.ai.quick.ask", Symbol.Send, "Ask", Submit);
        ask.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(ask, 1);
        row.Children.Add(_prompt);
        row.Children.Add(ask);
        return row;
    }

    private Border BuildChipRow() => new()
    {
        Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, FlashTokens.Space.S),
        Child = _chips,
    };

    private Grid BuildBody()
    {
        var body = new Grid { ColumnSpacing = 0 };
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _answerScroll.Padding = new Thickness(FlashTokens.Space.M);
        _answerScroll.Content = _answer;
        _sidePane.Width = FlashTokens.Notes.SidebarWidth;
        _sidePane.Background = NotesLook.Brush("FlashBgElevatedBrush");
        _sidePane.BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush");
        _sidePane.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0);
        _sidePane.Child = _side;
        AutomationProperties.SetAutomationId(_side, "flash.ai.quick.side");
        Grid.SetColumn(_sidePane, 1);
        body.Children.Add(_answerScroll);
        body.Children.Add(_sidePane);
        return body;
    }

    private Grid BuildFooter()
    {
        var footer = new Grid
        {
            MinHeight = NotesLook.FooterHeight,
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            ColumnSpacing = FlashTokens.Space.S,
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
        };
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _status.VerticalAlignment = VerticalAlignment.Center;
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        buttons.Children.Add(_stopButton);
        buttons.Children.Add(_copyButton);
        buttons.Children.Add(_pasteButton);
        buttons.Children.Add(_chatButton);
        Grid.SetColumn(buttons, 1);
        footer.Children.Add(_status);
        footer.Children.Add(buttons);
        return footer;
    }

    private static Button ActionButton(string automationId, Symbol symbol, string title, Action click)
    {
        var button = NotesLook.Pill(automationId, title, click);
        button.Content = NotesLook.Face(symbol, title, "FlashTextSecondaryBrush");
        NotesLook.Paint(button, isActive: false, "FlashFillControlBrush");
        return button;
    }

    private void RenderAll()
    {
        if (_isClosing)
        {
            return;
        }
        RenderPicker();
        RenderChips();
        RenderSide();
        RenderAnswer();
    }

    // With nothing picked here the core routes Quick AI itself ([ai_routing] quick route, else the chat's); the
    // picker shows that route and a pick overrides it for this window only.
    private void RenderPicker()
    {
        var (provider, model) = _provider.Length > 0 ? (_provider, _model) : _ai.QuickRoute();
        _picker.Content = AiLook.ModelPicker(_ai.Current, provider, model, (p, m) =>
        {
            _provider = p;
            _model = m;
        }, "flash.ai.quick.model");
    }

    private void RenderChips()
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        row.Children.Add(AiLook.Chips(_tags, OnChip, "flash.ai.quick"));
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
        // The screen is captured when its chip goes on, with this window out of the way.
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

    // The body is built once per stream; while it streams only the reply's Markdown tail, the tool cards and the
    // buttons change, so a tick never tears the answer down.
    private void RenderAnswer()
    {
        var stream = _ai.StreamOf(_streamId);
        var showsStream = _shownHistory is null && _streamId != 0;
        var text = ShownText();
        var body = _answer.Content as StackPanel;
        var key = showsStream ? _streamId : 0;
        if (body is null || _reply is null || _replyStream != key || (!showsStream && text.Length == 0))
        {
            body = new StackPanel { Spacing = FlashTokens.Space.S };
            body.Children.Add(new ContentControl { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch });
            body.Children.Add(new ContentControl { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch });
            if (_argumentCommand is { } pending)
            {
                body.Children.Add(ArgumentRow(pending));
            }
            if (showsStream || text.Length > 0)
            {
                var label = showsStream
                    ? (AiValues.IsCliProvider(stream.Provider) ? AiValues.CliDisplayName(stream.Provider) : stream.Model)
                    : "History";
                _reply = new AiLook.LiveReply(label, code => _ai.Copy(code), "flash.ai.quick.answer");
                body.Children.Add(_reply.Root);
            }
            else
            {
                _reply = null;
                body.Children.Add(AiLook.EmptyStarterCards((starterPrompt, tag) =>
                {
                    if (!string.IsNullOrWhiteSpace(tag))
                    {
                        _ = _tags.Add(tag);
                        RenderChips();
                    }
                    _prompt.Text = starterPrompt;
                    Submit();
                }, "Ask a CLI agent, a local model, or a cloud model. Pick @context chips above or type @ in your prompt."));
            }
            _replyStream = key;
            _answer.Content = body;
        }
        if (body.Children[0] is ContentControl events)
        {
            events.Content = showsStream && stream.ToolEvents.Count > 0 ? AiToolApprovalCard.BuildEvents(stream.ToolEvents, "flash.ai.quick.tool-events") : null;
        }
        if (body.Children[1] is ContentControl approvals)
        {
            approvals.Content = showsStream && stream.IsAwaitingToolApproval && stream.PendingToolCalls.Count > 0
                ? AiToolApprovalCard.BuildPending(stream.StreamId, stream.PendingToolCalls, (sid, cid, decision) => _ = _ai.DecideToolCall(sid, cid, decision), "flash.ai.quick.approval")
                : null;
        }
        if (showsStream && stream.Model.Length > 0)
        {
            _reply?.SetModel(AiValues.IsCliProvider(stream.Provider) ? AiValues.CliDisplayName(stream.Provider) : stream.Model);
        }
        _reply?.Update(text, isStreaming: showsStream && stream.IsStreaming);
        if (showsStream)
        {
            _reply?.FailFrom(stream);
        }
        var active = showsStream && stream.IsActive;
        var hasContent = showsStream || text.Length > 0;
        _stopButton.Visibility = active ? Visibility.Visible : Visibility.Collapsed;
        _copyButton.Visibility = _pasteButton.Visibility = _chatButton.Visibility = hasContent ? Visibility.Visible : Visibility.Collapsed;
        _copyButton.IsEnabled = _pasteButton.IsEnabled = text.Length > 0;
        _chatButton.IsEnabled = showsStream && stream.Prompt.Length > 0 && !active;
        _status.Text = _shownHistory is not null
            ? "From history"
            : showsStream ? StatusOf(stream) : "";
        if (active)
        {
            _ = DispatcherQueue.TryEnqueue(() => _answerScroll.ChangeView(null, _answerScroll.ScrollableHeight, null, disableAnimation: true));
        }
    }

    // A command whose prompt takes an {argument} (Translate's language) asks for it before it runs.
    private Grid ArgumentRow(AiCommand command)
    {
        var field = NotesLook.Field("flash.ai.quick.argument", ArgumentHint(command), FlashTokens.Notes.PillHeight);
        var run = ActionButton("flash.ai.quick.argument-run", Symbol.Play, "Ask", () => RunCommand(command, field.Text));
        field.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                RunCommand(command, field.Text);
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                _argumentCommand = null;
                _replyStream = ulong.MaxValue;
                RenderAnswer();
            }
        };
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var title = NotesLook.Line(command.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush");
        Grid.SetColumn(field, 1);
        Grid.SetColumn(run, 2);
        row.Children.Add(title);
        row.Children.Add(field);
        row.Children.Add(run);
        row.Loaded += (_, _) => _ = field.Focus(FocusState.Programmatic);
        return row;
    }

    private static string ArgumentHint(AiCommand command) =>
        command.Id == AiSelectionPalette.TranslateId ? "Language, like German" : "Argument";

    private static string StatusOf(AiStream stream)
    {
        var line = AiValues.StatusLine(stream);
        return stream.Model.Length > 0 ? $"{line} · {stream.Model}" : line;
    }

    private string ShownText()
    {
        if (_shownHistory is not null)
        {
            return _shownHistory;
        }
        return _streamId == 0 ? "" : _ai.StreamOf(_streamId).Text;
    }

    private void ToggleSide(SidePane pane)
    {
        _sideShown = _sideShown == pane ? SidePane.None : pane;
        if (_sideShown == SidePane.History)
        {
            _history = _ai.QuickHistory();
        }
        else if (_sideShown == SidePane.Commands)
        {
            _commands = _ai.Commands();
        }
        RenderSide();
    }

    private void RenderSide()
    {
        _sidePane.Visibility = _sideShown == SidePane.None ? Visibility.Collapsed : Visibility.Visible;
        NotesLook.Paint(_historyButton, _sideShown == SidePane.History, "FlashBgElevatedBrush");
        NotesLook.Paint(_commandsButton, _sideShown == SidePane.Commands, "FlashBgElevatedBrush");
        _historyButton.Content = NotesLook.Face(Symbol.Clock, null, "FlashTextSecondaryBrush");
        _commandsButton.Content = NotesLook.Face(Symbol.Library, null, "FlashTextSecondaryBrush");
        _side.Items.Clear();
        IEnumerable<(string Title, string Caption)> rows = _sideShown switch
        {
            SidePane.History => _history.Select(h => (h.Prompt, h.Model)),
            SidePane.Commands => _commands.Select(c => (c.Title, c.Slug.Length > 0 ? $"/{c.Slug}" : c.IsBuiltin ? "Built in" : "Custom")),
            _ => [],
        };
        foreach (var (title, caption) in rows)
        {
            var cell = new StackPanel { Spacing = 0, Padding = new Thickness(FlashTokens.Space.Xs) };
            cell.Children.Add(NotesLook.Line(title, "SettingsBody", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            cell.Children.Add(NotesLook.Line(caption, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            _side.Items.Add(new ListViewItem { Content = cell, Style = SettingsUi.StyleOf("SettingsListItem") });
        }
        if (_sideShown == SidePane.History && _history.Count > 0)
        {
            var clear = NotesLook.Pill("flash.ai.quick.history-clear", "Clear History", () =>
            {
                _ = _ai.ClearQuickHistory();
                _history = [];
                _shownHistory = null;
                RenderSide();
                RenderAnswer();
            });
            clear.Content = NotesLook.Face(Symbol.Delete, "Clear History", "FlashTextSecondaryBrush");
            _side.Items.Add(clear);
        }
    }

    private void PickSide()
    {
        var index = _side.SelectedIndex;
        if (index < 0)
        {
            return;
        }
        if (_sideShown == SidePane.History && index < _history.Count)
        {
            _shownHistory = _history[index].Response;
            _prompt.Text = _history[index].Prompt;
            RenderAnswer();
        }
        else if (_sideShown == SidePane.Commands && index < _commands.Count)
        {
            var command = _commands[index];
            _shownHistory = null;
            if (command.Prompt.Contains("{argument}", StringComparison.Ordinal))
            {
                _argumentCommand = command;
                _replyStream = ulong.MaxValue;
                RenderAnswer();
            }
            else
            {
                RunCommand(command, "");
            }
        }
        _side.SelectedIndex = -1;
    }

    // The window holds the focus, so the command works on what is typed, else on the core's selection.
    private void RunCommand(AiCommand command, string argument)
    {
        _argumentCommand = null;
        if (_ai.Ask(new AiAsk
        {
            CommandId = command.Id,
            Selection = _prompt.Text.Trim(),
            Argument = argument.Trim(),
            Provider = _provider,
            Model = _model,
            ContextTags = (string[])[.. _tags],
        }) is { } stream)
        {
            _streamId = stream.StreamId;
        }
        _replyStream = ulong.MaxValue;
        RenderAnswer();
    }

    private void Submit()
    {
        var prompt = _prompt.Text.Trim();
        if (prompt.Length == 0)
        {
            return;
        }
        // A typed @screen is captured at the ask, not while typing: the capture hides this window.
        if (_ai.NeedsScreen(prompt, (string[])[.. _tags]) && CaptureRequested is { } capture)
        {
            capture(() => AskNow(prompt));
            return;
        }
        AskNow(prompt);
    }

    private void AskNow(string prompt)
    {
        _shownHistory = null;
        _argumentCommand = null;
        if (_ai.Ask(new AiAsk { Prompt = prompt, Provider = _provider, Model = _model, ContextTags = (string[])[.. _tags] }) is { } stream)
        {
            _streamId = stream.StreamId;
            _ = _tags.Remove("@screen");
            RenderChips();
        }
        RenderAnswer();
    }

    // The answer goes to the app the window was opened over, which comes back to the front as the window hides.
    private void PasteAnswer()
    {
        var text = ShownText();
        if (text.Length == 0)
        {
            return;
        }
        AppWindow.Hide();
        _ai.Paste(text);
    }

    private void Promote()
    {
        if (_ai.PromoteQuickToChat() is { } chat)
        {
            AppWindow.Hide();
            ContinueInChat?.Invoke(chat.Id);
        }
    }

    private void OnStreamChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (!_isClosing && _streamId != 0 && IsShown)
        {
            RenderAnswer();
        }
    });

    private void OnStateChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (!_isClosing)
        {
            RenderPicker();
        }
    });

    private void OnPromptKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter && !_isComposing && !IsDown(VirtualKey.Shift) && !IsDown(VirtualKey.Control))
        {
            e.Handled = true;
            Submit();
        }
    }

    // Ctrl+Enter continues in AI Chat, Ctrl+K lists the AI Commands, Ctrl+Y the history; Esc stops an answer,
    // then hides the window.
    private void OnWindowKey(object sender, KeyRoutedEventArgs e)
    {
        var control = IsDown(VirtualKey.Control);
        switch (e.Key)
        {
            case VirtualKey.Enter when control:
                e.Handled = true;
                Promote();
                return;
            case VirtualKey.K when control:
                e.Handled = true;
                ToggleSide(SidePane.Commands);
                return;
            case VirtualKey.Y when control:
                e.Handled = true;
                ToggleSide(SidePane.History);
                return;
            case VirtualKey.Escape:
                e.Handled = true;
                if (_ai.StreamOf(_streamId).IsActive)
                {
                    _ai.Cancel(_streamId);
                    return;
                }
                AppWindow.Hide();
                return;
            default:
                return;
        }
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    // A close hides the window: the prompt, the picked model and the chips are there when it opens again.
    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isClosing)
        {
            return;
        }
        args.Cancel = true;
        sender.Hide();
    }

    private void Unhook()
    {
        _ai.StreamChanged -= OnStreamChanged;
        _ai.Changed -= OnStateChanged;
    }
}
