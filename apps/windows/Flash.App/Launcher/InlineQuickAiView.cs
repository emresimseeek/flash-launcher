using Flash.App.AI;
using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Flash.App.Launcher;

/// <summary>
/// Quick AI inside the launcher, under the search field: the context chips and a compact model pill over the
/// answer, which grows in place while it streams (only its last block is rebuilt on a tick), the tool cards, a
/// follow-up field that carries the exchange on as a chat, and the action bar (Enter Paste, Ctrl+C Copy,
/// Ctrl+Enter Continue in Chat, Pop Out, Esc Back). The view owns the id of its stream, so an AI Chat answering at
/// the same time never shows here. Every metric and brush is a token.
/// </summary>
internal sealed class InlineQuickAiView
{
    private readonly AiController _ai;
    private readonly HashSet<string> _tags = new(StringComparer.Ordinal);
    private readonly ContentControl _chips = new() { IsTabStop = false };
    private readonly ContentControl _pill = new() { IsTabStop = false };
    private readonly ContentControl _tools = new() { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private readonly ContentControl _approvals = new() { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private readonly Border _replySlot = new();
    private readonly ScrollViewer _scroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    private readonly TextBox _followUp;
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush");
    private Button? _pasteButton;
    private Button? _copyButton;
    private Button? _continueButton;
    private AiLook.LiveReply? _reply;
    private string _provider = "";
    private string _model = "";
    private string _chatId = "";
    private int _toolCount = -1;
    private string _pending = "";

    /// <summary>A view over the shared controller.</summary>
    public InlineQuickAiView(AiController ai)
    {
        _ai = ai;
        _followUp = NotesLook.Field("flash.launcher.ai.follow-up", "Ask a follow-up…", NotesLook.PillHeight);
        _followUp.KeyDown += (_, e) =>
        {
            var control = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
            if (e.Key == VirtualKey.Enter && control)
            {
                e.Handled = true;
                ContinueInChat();
            }
            else if (e.Key == VirtualKey.Enter && _followUp.Text.Trim().Length > 0)
            {
                e.Handled = true;
                FollowUp(_followUp.Text.Trim());
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                if (IsActive)
                {
                    Stop();
                }
                else
                {
                    BackRequested?.Invoke();
                }
            }
        };
        Root = Build();
    }

    /// <summary>The surface the launcher mounts.</summary>
    public Grid Root { get; }

    /// <summary>The stream on show (0 before the first question).</summary>
    public ulong StreamId { get; private set; }

    /// <summary>The prompt last asked, so Enter on the same text pastes instead of asking again.</summary>
    public string LastPrompt { get; private set; } = "";

    /// <summary>The answer so far.</summary>
    public string Text => _ai.StreamOf(StreamId).Text;

    /// <summary>Whether an answer is arriving or waiting on an approval.</summary>
    public bool IsActive => _ai.StreamOf(StreamId).IsActive;

    /// <summary>Whether a finished answer has text to paste or copy.</summary>
    public bool HasReply => StreamId != 0 && !IsActive && Text.Length > 0;

    /// <summary>Raised with the answer for Paste (the launcher hides, then pastes into the app behind it).</summary>
    public event Action<string>? PasteRequested;

    /// <summary>Raised with the chat the exchange moved to.</summary>
    public event Action<string>? ContinueRequested;

    /// <summary>Raised with the prompt to carry to the floating Quick AI window.</summary>
    public event Action<string>? PopOutRequested;

    /// <summary>Raised when Esc or Back leaves the view.</summary>
    public event Action? BackRequested;

    /// <summary>Asks <paramref name="prompt"/> with the chips chosen; false when the core refused.</summary>
    public bool Ask(string prompt)
    {
        var text = prompt.Trim();
        if (text.Length == 0)
        {
            return false;
        }
        if (IsActive)
        {
            _ai.Cancel(StreamId);
        }
        if (_ai.Ask(new AiAsk { Prompt = text, Provider = _provider, Model = _model, ContextTags = (string[])[.. _tags] }) is not { } stream)
        {
            _status.Text = _ai.LastLine ?? "";
            return false;
        }
        LastPrompt = text;
        _chatId = "";
        Track(stream.StreamId);
        return true;
    }

    /// <summary>Stops the answer.</summary>
    public void Stop()
    {
        if (StreamId != 0 && IsActive)
        {
            _ai.Cancel(StreamId);
        }
    }

    /// <summary>Copies the answer.</summary>
    public void Copy()
    {
        if (Text.Length > 0)
        {
            _ai.Copy(Text);
            _status.Text = "Copied";
        }
    }

    /// <summary>Moves the exchange into AI Chat.</summary>
    public void ContinueInChat()
    {
        if (_chatId.Length == 0 && _ai.PromoteQuickToChat() is { } chat)
        {
            _chatId = chat.Id;
        }
        if (_chatId.Length > 0)
        {
            ContinueRequested?.Invoke(_chatId);
        }
    }

    /// <summary>Pastes the finished answer.</summary>
    public void Paste()
    {
        if (HasReply)
        {
            PasteRequested?.Invoke(Text);
        }
    }

    /// <summary>Forgets the shown answer (the launcher was left or hidden); a running one keeps going in the core.</summary>
    public void Reset()
    {
        StreamId = 0;
        LastPrompt = "";
        _chatId = "";
        _followUp.Text = "";
        _status.Text = "";
        _reply = null;
        _replySlot.Child = BuildIdleHero();
        _tools.Content = null;
        _approvals.Content = null;
        UpdateReplyChrome();
    }

    private static StackPanel BuildIdleHero()
    {
        var hero = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.Xl, FlashTokens.Space.L, FlashTokens.Space.L),
            MaxWidth = FlashTokens.Ai.BubbleMaxWidth,
        };
        var mark = AiLook.BrandBadge(
            FlashTokens.Launcher.StoreIconSize,
            FlashTokens.Radius.Row,
            FlashTokens.Icon.Semantic.Size);
        mark.HorizontalAlignment = HorizontalAlignment.Center;
        var title = NotesLook.Line("Ask Flash AI", "SettingsHeading", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
        title.HorizontalAlignment = HorizontalAlignment.Center;
        var hint = NotesLook.Line(
            "Press Enter to send your question, or toggle @context chips above.",
            "SettingsNote",
            FlashTokens.Font.Size.Footer,
            "FlashTextSecondaryBrush");
        hint.HorizontalAlignment = HorizontalAlignment.Center;
        hint.TextAlignment = TextAlignment.Center;
        hint.TextWrapping = TextWrapping.Wrap;
        hero.Children.Add(mark);
        hero.Children.Add(title);
        hero.Children.Add(hint);
        return hero;
    }

    private void UpdateReplyChrome()
    {
        var started = StreamId != 0;
        var ready = HasReply;
        _followUp.Visibility = started ? Visibility.Visible : Visibility.Collapsed;
        if (_pasteButton is not null)
        {
            _pasteButton.Visibility = started ? Visibility.Visible : Visibility.Collapsed;
            _pasteButton.IsEnabled = ready;
        }
        if (_copyButton is not null)
        {
            _copyButton.Visibility = started ? Visibility.Visible : Visibility.Collapsed;
            _copyButton.IsEnabled = ready;
        }
        if (_continueButton is not null)
        {
            _continueButton.Visibility = started ? Visibility.Visible : Visibility.Collapsed;
            _continueButton.IsEnabled = started && !IsActive;
        }
    }

    /// <summary>A stream changed: only this view's own stream redraws, and only its changed parts.</summary>
    public void OnStreamChanged()
    {
        if (StreamId == 0 || _reply is null)
        {
            return;
        }
        var stream = _ai.StreamOf(StreamId);
        if (stream.ToolEvents.Count != _toolCount)
        {
            _toolCount = stream.ToolEvents.Count;
            _tools.Content = stream.ToolEvents.Count > 0 ? AiToolApprovalCard.BuildEvents(stream.ToolEvents, "flash.launcher.ai.tool-events") : null;
        }
        var pending = stream.IsAwaitingToolApproval ? string.Join(',', stream.PendingToolCalls.Select(c => c.CallId)) : "";
        if (pending != _pending)
        {
            _pending = pending;
            _approvals.Content = pending.Length > 0
                ? AiToolApprovalCard.BuildPending(stream.StreamId, stream.PendingToolCalls, (sid, cid, d) => _ = _ai.DecideToolCall(sid, cid, d), "flash.launcher.ai.approval")
                : null;
        }
        if (stream.Model.Length > 0)
        {
            _reply.SetModel(AiValues.IsCliProvider(stream.Provider) ? AiValues.CliDisplayName(stream.Provider) : stream.Model);
        }
        _reply.Update(stream.Text, stream.IsStreaming);
        _reply.FailFrom(stream);
        _status.Text = stream.IsFinished && stream.Status != AiValues.StatusError ? AiValues.StatusLine(stream) : "";
        UpdateReplyChrome();
        _ = _scroll.ChangeView(null, _scroll.ScrollableHeight, null, disableAnimation: true);
    }

    /// <summary>The model pill and chips drawn again (a setting or the providers changed).</summary>
    public void OnStateChanged()
    {
        var (provider, model) = _provider.Length > 0 ? (_provider, _model) : _ai.QuickRoute();
        _pill.Content = AiLook.ModelPill(_ai.Current, provider, model, (p, m) =>
        {
            _provider = p;
            _model = m;
            OnStateChanged();
        }, "flash.launcher.ai.model");
        RenderChips();
    }

    private void Track(ulong streamId)
    {
        StreamId = streamId;
        _toolCount = -1;
        _pending = "";
        _reply = new AiLook.LiveReply("", code => _ai.Copy(code), "flash.launcher.ai.answer");
        // Fill the inline column flush with the chips and follow-up box instead of centering at Bubble/ContentMaxWidth.
        _reply.Root.MaxWidth = double.PositiveInfinity;
        _replySlot.Child = _reply.Root;
        _tools.Content = null;
        _approvals.Content = null;
        OnStreamChanged();
    }

    // A follow-up carries the exchange on as a chat, so the model sees the question and answer before it.
    private void FollowUp(string prompt)
    {
        if (_chatId.Length == 0 && _ai.PromoteQuickToChat() is { } chat)
        {
            _chatId = chat.Id;
        }
        if (_chatId.Length == 0 || _ai.SendChat(_chatId, new AiAsk { Prompt = prompt, Provider = _provider, Model = _model, ContextTags = (string[])[.. _tags] }) is not { } stream)
        {
            _status.Text = _ai.LastLine ?? "";
            return;
        }
        _followUp.Text = "";
        LastPrompt = prompt;
        Track(stream.StreamId);
    }

    private Grid Build()
    {
        var root = new Grid
        {
            Padding = new Thickness(FlashTokens.Launcher.ContentInset, FlashTokens.Space.S, FlashTokens.Launcher.ContentInset, FlashTokens.Space.S),
            RowSpacing = FlashTokens.Space.S,
        };
        AutomationProperties.SetAutomationId(root, "flash.launcher.ai");
        foreach (var height in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            root.RowDefinitions.Add(new RowDefinition { Height = height });
        }

        var top = new Grid { ColumnSpacing = FlashTokens.Space.S };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _chips.VerticalAlignment = VerticalAlignment.Center;
        _pill.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_pill, 1);
        top.Children.Add(_chips);
        top.Children.Add(_pill);

        var body = new StackPanel { Spacing = FlashTokens.Space.S };
        body.Children.Add(_tools);
        body.Children.Add(_approvals);
        body.Children.Add(_replySlot);
        _scroll.Content = body;
        AutomationProperties.SetAutomationId(_scroll, "flash.launcher.ai.scroll");

        var bar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _status.VerticalAlignment = VerticalAlignment.Center;
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        _pasteButton = Action("flash.launcher.ai.paste", "Paste Reply", ["Enter"], Paste);
        _copyButton = Action("flash.launcher.ai.copy", "Copy Reply", ["Ctrl", "C"], Copy);
        _continueButton = Action("flash.launcher.ai.continue", "Continue in Chat", ["Ctrl", "Enter"], ContinueInChat);
        actions.Children.Add(_pasteButton);
        actions.Children.Add(_copyButton);
        actions.Children.Add(_continueButton);
        actions.Children.Add(Action("flash.launcher.ai.pop-out", "Pop Out", [], () => PopOutRequested?.Invoke(LastPrompt)));
        actions.Children.Add(Action("flash.launcher.ai.back", "Back", ["Esc"], () => BackRequested?.Invoke()));
        Grid.SetColumn(actions, 1);
        bar.Children.Add(_status);
        bar.Children.Add(actions);

        UIElement[] rows = [top, _scroll, _followUp, bar];
        for (var i = 0; i < rows.Length; i++)
        {
            Grid.SetRow((FrameworkElement)rows[i], i);
            root.Children.Add(rows[i]);
        }
        Reset();
        return root;
    }

    private void RenderChips()
    {
        var chips = AiLook.Chips(_tags, (tag, on) =>
        {
            if (on)
            {
                _ = _tags.Add(tag);
            }
            else
            {
                _ = _tags.Remove(tag);
            }
            RenderChips();
        }, "flash.launcher.ai");
        // The launcher has no capture step, so a screenshot is the floating window's (Pop Out).
        foreach (var chip in chips.Children.OfType<Button>().Where(b => AutomationProperties.GetAutomationId(b).EndsWith(".screen", StringComparison.Ordinal)).ToList())
        {
            _ = chips.Children.Remove(chip);
        }
        _chips.Content = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = chips,
        };
    }

    // One action: its words and its keycaps, as the launcher footer names a row action.
    private static Button Action(string automationId, string title, string[] caps, Action click)
    {
        var face = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        face.Children.Add(NotesLook.Line(title, "SettingsBody", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        if (caps.Length > 0)
        {
            face.Children.Add(SettingsUi.Keycaps(caps));
        }
        var button = NotesLook.Pill(automationId, caps.Length > 0 ? $"{title}, {string.Join('+', caps)}" : title, click);
        button.Content = face;
        NotesLook.Paint(button, isActive: false, "FlashBgWindowBrush");
        return button;
    }
}
