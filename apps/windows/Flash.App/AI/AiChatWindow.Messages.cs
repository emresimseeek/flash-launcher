using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Windows.Storage.Pickers;

namespace Flash.App.AI;

/// <summary>
/// The conversation: kept messages are drawn once per load; while this chat's answer streams only the trailing
/// live reply, its tool pills and its approval cards change. Each message shows its hover actions (Edit &amp;
/// Resend, Copy, Paste into Last App, Regenerate, Retry with Model), and the view follows the tail only while the
/// user has not scrolled up.
/// </summary>
internal sealed partial class AiChatWindow
{
    private readonly StackPanel _messages = new() { Spacing = FlashTokens.Space.L, MaxWidth = FlashTokens.Ai.ContentMaxWidth };
    private readonly ScrollViewer _messagesScroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
    private readonly ContentControl _liveTools = new() { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private readonly ContentControl _liveApprovals = new() { IsTabStop = false, HorizontalContentAlignment = HorizontalAlignment.Stretch };
    private AiLook.LiveReply? _liveReply;
    private int _liveToolCount = -1;
    private string _livePending = "";
    private bool _followTail = true;

    private void RenderMessages()
    {
        _messages.Children.Clear();
        _liveReply = null;
        var messages = _detail?.Messages ?? [];
        var stream = _ai.StreamOf(_streamId);
        var live = _streamId != 0 && stream.Mode == "chat" && stream.ChatId == _chatId && !stream.IsFinished;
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
        var lastAssistant = messages.Count > 0 && !messages[^1].IsUser ? messages.Count - 1 : -1;
        for (var i = 0; i < messages.Count; i++)
        {
            _messages.Children.Add(MessageRow(messages[i], i, isLast: i == lastAssistant && !live));
        }
        if (live)
        {
            _messages.Children.Add(_liveTools);
            _messages.Children.Add(_liveApprovals);
            _liveReply = new AiLook.LiveReply(ModelLabel(stream.Provider, stream.Model), code => _ai.Copy(code), "flash.ai.chat.message.live");
            _messages.Children.Add(_liveReply.Root);
            _liveToolCount = -1;
            _livePending = "";
            UpdateLive(stream);
        }
        PaintSend();
        _status.Text = stream.ChatId == _chatId && _chatId.Length > 0 && stream.Status == AiValues.StatusError ? AiValues.StatusLine(stream) : "";
        _followTail = true;
        ScrollToEnd();
    }

    // One tick of this chat's answer: the reply's tail, and the tool pills or approvals only when they changed.
    private void UpdateLive(AiStream stream)
    {
        if (_liveReply is null)
        {
            return;
        }
        if (stream.ToolEvents.Count != _liveToolCount)
        {
            _liveToolCount = stream.ToolEvents.Count;
            _liveTools.Content = stream.ToolEvents.Count > 0 ? AiToolApprovalCard.BuildEvents(stream.ToolEvents, "flash.ai.chat.tool-events") : null;
        }
        var pending = stream.IsAwaitingToolApproval ? string.Join(',', stream.PendingToolCalls.Select(c => c.CallId)) : "";
        if (pending != _livePending)
        {
            _livePending = pending;
            _liveApprovals.Content = pending.Length > 0
                ? AiToolApprovalCard.BuildPending(stream.StreamId, stream.PendingToolCalls, Decide, "flash.ai.chat.approval", allowChatWide: true)
                : null;
        }
        if (stream.Model.Length > 0)
        {
            _liveReply.SetModel(ModelLabel(stream.Provider, stream.Model));
        }
        _liveReply.Update(stream.Text, stream.IsStreaming);
        _liveReply.FailFrom(stream);
        _status.Text = AiValues.StatusLine(stream);
        PaintSend();
        if (_followTail)
        {
            ScrollToEnd();
        }
    }

    private void Decide(ulong streamId, string callId, AiToolDecision decision)
    {
        _ = _ai.DecideToolCall(streamId, callId, decision);
        if (decision == AiToolDecision.AllowReadOnlySession && _chatId.Length > 0)
        {
            _ = _ai.AllowReadOnlyTools(_chatId, true);
        }
    }

    private void ScrollToEnd() =>
        _ = DispatcherQueue.TryEnqueue(() => _messagesScroll.ChangeView(null, _messagesScroll.ScrollableHeight, null, disableAnimation: true));

    private void OnStreamChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (_isClosing || _streamId == 0)
        {
            return;
        }
        var stream = _ai.StreamOf(_streamId);
        if (stream.ChatId.Length > 0 && stream.ChatId != _chatId)
        {
            return;
        }
        if (stream.IsFinished)
        {
            _detail = _ai.Chat(_chatId);
            _streamId = 0;
            _ = _chatStreams.Remove(_chatId);
            RenderMessages();
            ReloadChats();
            // A failed or stopped answer says so under the composer; a finished one says nothing.
            _status.Text = stream.Status == AiValues.StatusDone ? "" : AiValues.StatusLine(stream);
            return;
        }
        if (_liveReply is null)
        {
            RenderMessages();
            return;
        }
        UpdateLive(stream);
    });

    private FrameworkElement MessageRow(AiMessage msg, int index, bool isLast)
    {
        var id = $"flash.ai.chat.message.{index}";
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, Visibility = Visibility.Collapsed };
        AutomationProperties.SetAutomationId(actions, id + ".actions");
        FrameworkElement body;
        if (msg.IsUser)
        {
            actions.HorizontalAlignment = HorizontalAlignment.Right;
            actions.Children.Add(IconPill(id + ".edit", Symbol.Edit, "Edit & Resend", () => BeginEdit(msg)));
            actions.Children.Add(IconPill(id + ".copy", Symbol.Copy, "Copy Message", () => _ai.Copy(msg.Content)));
            body = AiLook.UserBubble(msg.Content, msg.ContextTags, id, msg.Attachments.Select(a => a.Label).ToList());
        }
        else
        {
            actions.Children.Add(IconPill(id + ".copy", Symbol.Copy, "Copy Reply", () => _ai.Copy(msg.Content)));
            actions.Children.Add(IconPill(id + ".paste", Symbol.Paste, "Paste into Last App", () =>
            {
                AppWindow.Hide();
                _ai.Paste(msg.Content);
            }));
            if (isLast)
            {
                actions.Children.Add(IconPill(id + ".regenerate", Symbol.Refresh, "Regenerate", () => Regenerate("", "")));
                actions.Children.Add(RetryWithModel(id + ".retry-model"));
            }
            var reply = new AiLook.LiveReply(ModelLabel("", msg.Model), code => _ai.Copy(code), id);
            reply.Update(msg.Content, isStreaming: false);
            if (msg.ToolEvents.Count > 0)
            {
                reply.Root.Children.Insert(1, AiToolApprovalCard.BuildEvents(msg.ToolEvents, id + ".tools"));
            }
            body = reply.Root;
        }
        var row = new StackPanel { Spacing = FlashTokens.Space.Xs, Background = NotesLook.Brush("FlashBgWindowBrush") };
        row.Children.Add(body);
        // The actions keep their height while hidden, so hovering a message never moves the ones under it.
        row.Children.Add(new Border { Height = NotesLook.PillHeight, Child = actions });
        row.PointerEntered += (_, _) => actions.Visibility = Visibility.Visible;
        row.PointerExited += (_, _) => actions.Visibility = Visibility.Collapsed;
        return row;
    }

    // Retry with Model: the usable models, the current one ticked; a pick asks the last turn again with it.
    private Button RetryWithModel(string automationId)
    {
        var button = IconPill(automationId, Symbol.Switch, "Retry with Model", () => { });
        var menu = new MenuFlyout();
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            foreach (var m in _ai.UsableModels)
            {
                var item = new ToggleMenuFlyoutItem { Text = AiLook.PickerLabel(_ai.Current, m), IsChecked = m.Id == _model && m.ProviderId == AiValues.ProviderId(_provider) };
                item.Click += (_, _) => Regenerate(m.ProviderId, m.Id);
                menu.Items.Add(item);
            }
            if (menu.Items.Count == 0)
            {
                menu.Items.Add(new MenuFlyoutItem { Text = "No ready model · Settings › AI", IsEnabled = false });
            }
        };
        button.Flyout = menu;
        return button;
    }

    private void Regenerate(string provider, string model)
    {
        if (_chatId.Length == 0 || _ai.RegenerateChat(_chatId, provider, model) is not { } stream)
        {
            return;
        }
        if (provider.Length > 0)
        {
            _provider = provider;
            _model = model;
            RenderPicker();
        }
        _streamId = stream.StreamId;
        _chatStreams[_chatId] = stream.StreamId;
        _detail = _ai.Chat(_chatId);
        RenderMessages();
    }

    private string ModelLabel(string provider, string model) =>
        AiValues.IsCliProvider(provider) ? AiValues.CliDisplayName(provider) : model;

    // The chat as Markdown, saved where the user picks (the core writes the document, this window the file).
    private async Task ExportChatAsync()
    {
        if (_chatId.Length == 0 || _ai.ExportChat(_chatId) is not { } export)
        {
            return;
        }
        try
        {
            var picker = new FileSavePicker(AppWindow.Id)
            {
                SuggestedFileName = SafeName(export.Title),
                ShowOverwritePrompt = true,
            };
            picker.FileTypeChoices.Add("Markdown", new List<string> { ".md" });
            var result = await picker.PickSaveFileAsync();
            if (result?.Path is not { Length: > 0 } path)
            {
                return;
            }
            await File.WriteAllTextAsync(path, export.Markdown + "\n").ConfigureAwait(true);
            _status.Text = "Chat exported";
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            // The path is the user's; only the failure's type is logged.
            AppLog.Warn($"ai chat export failed type={e.GetType().Name}");
            _status.Text = "The chat could not be saved there";
        }
    }

    private static string SafeName(string title)
    {
        var invalid = Path.GetInvalidFileNameChars();
        var name = new string(title.Select(c => invalid.Contains(c) ? '-' : c).ToArray()).Trim();
        return name.Length == 0 ? "Flash AI Chat" : name;
    }
}
