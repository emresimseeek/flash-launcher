using Flash.App.Launcher;
using Flash.Kit.AI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>
/// Inline Quick AI in the launcher, as on the Mac: "? " typed first in the root search (when the prefix is on) or Tab
/// on a typed query (when Tab asks AI) answers under the search field instead of opening the floating window, as
/// long as Settings › AI keeps Quick AI inline. While it shows, Enter asks (or pastes a finished answer for the
/// same question), Ctrl+C copies the answer when no text is selected in the field, Ctrl+Enter continues in AI Chat
/// and Esc stops the answer, then goes back to the search.
/// </summary>
public sealed partial class LauncherWindow
{
    private const string AiPrefix = "? ";
    private InlineQuickAiView? _inlineAi;
    private bool _inlineAiUp;
    private bool _inlineAiByPrefix;

    /// <summary>The AI the inline view asks, once the core started.</summary>
    internal Func<AiController?>? InlineAiSource { get; set; }

    private AiController? InlineAiController => InlineAiSource?.Invoke();

    /// <summary>Pastes an inline answer into the app behind the launcher.</summary>
    internal Action<string>? PasteInlineAnswer { get; set; }

    /// <summary>Runs as the panel shows, while the app the user came from is still in front (@window).</summary>
    internal Action? ShowingPanel { get; set; }

    /// <summary>Opens AI Chat on a chat.</summary>
    internal Action<string>? OpenAiChat { get; set; }

    private bool InlineAiNow() => _inlineAiUp && _inlineAi is not null;

    // Inline only while the AI is on and Settings › AI keeps Quick AI in the launcher.
    private bool InlineAiAllowed() => InlineAiController?.Current is { Enabled: true, Routing.QuickInlineMode: true };

    private InlineQuickAiView? EnsureInlineAi()
    {
        if (_inlineAi is not null || InlineAiController is not { } ai)
        {
            return _inlineAi;
        }
        var view = new InlineQuickAiView(ai);
        view.PasteRequested += text => PasteInlineAnswer?.Invoke(text);
        view.ContinueRequested += chatId =>
        {
            CloseInlineAi(clearField: true);
            OpenAiChat?.Invoke(chatId);
        };
        view.PopOutRequested += prompt =>
        {
            CloseInlineAi(clearField: true);
            OpenQuickAi?.Invoke(prompt);
        };
        view.BackRequested += () => CloseInlineAi(clearField: true);
        ai.StreamChanged += () => DispatcherQueue.TryEnqueue(() =>
        {
            if (_inlineAiUp)
            {
                view.OnStreamChanged();
            }
        });
        ai.Changed += () => DispatcherQueue.TryEnqueue(() =>
        {
            if (_inlineAiUp)
            {
                view.OnStateChanged();
            }
        });
        _inlineAi = view;
        return view;
    }

    /// <summary>
    /// The search text changed. "? " first opens the inline view (the rest is the question, asked on Enter); while
    /// the view was opened by the prefix, taking the prefix away goes back to the search. True when the text is the
    /// view's and not a search.
    /// </summary>
    private bool InlineAiText(string text)
    {
        if (_session is not { InScope: false })
        {
            return false;
        }
        if (text.StartsWith(AiPrefix, StringComparison.Ordinal)
            && InlineAiController?.Current.Routing.QuickPrefixEnabled == true
            && InlineAiAllowed())
        {
            if (!_inlineAiUp)
            {
                OpenInlineAi(byPrefix: true, ask: null);
            }
            return true;
        }
        if (_inlineAiUp && _inlineAiByPrefix)
        {
            CloseInlineAi(clearField: false);
            return false;
        }
        return _inlineAiUp;
    }

    /// <summary>Tab on a typed root query: inline when allowed, else the floating window.</summary>
    private void OpenQuickAiFromTab(string text)
    {
        if (InlineAiAllowed() && EnsureInlineAi() is not null)
        {
            OpenInlineAi(byPrefix: false, ask: text);
            return;
        }
        OpenQuickAi?.Invoke(text);
    }

    private void OpenInlineAi(bool byPrefix, string? ask)
    {
        if (EnsureInlineAi() is not { } view)
        {
            return;
        }
        view.Reset();
        view.OnStateChanged();
        _inlineAiUp = true;
        _inlineAiByPrefix = byPrefix;
        _timing.Line(byPrefix ? "inline-ai open=prefix" : "inline-ai open=tab");
        if (ask is { Length: > 0 })
        {
            _ = view.Ask(ask);
        }
        Render();
    }

    private void CloseInlineAi(bool clearField)
    {
        if (!_inlineAiUp)
        {
            return;
        }
        _inlineAiUp = false;
        _inlineAiByPrefix = false;
        _inlineAi?.Reset();
        PluginSurface.Child = null;
        PluginSurface.VerticalAlignment = VerticalAlignment.Top;
        PluginSurface.Visibility = Visibility.Collapsed;
        if (clearField)
        {
            Query.Text = "";
            _session?.TextChanged("");
        }
        Render();
        _ = Query.Focus(FocusState.Programmatic);
    }

    // A hide leaves the view; the next show starts at the search, a running answer still ends in the core.
    private void HideInlineAi()
    {
        if (!_inlineAiUp)
        {
            return;
        }
        _inlineAiUp = false;
        _inlineAiByPrefix = false;
        _inlineAi?.Reset();
        PluginSurface.Child = null;
        PluginSurface.VerticalAlignment = VerticalAlignment.Top;
        PluginSurface.Visibility = Visibility.Collapsed;
        Query.Text = "";
    }

    private bool RenderInlineAi()
    {
        if (!InlineAiNow())
        {
            return false;
        }
        _richUiHost.Clear();
        if (!ReferenceEquals(PluginSurface.Child, _inlineAi!.Root))
        {
            PluginSurface.Child = _inlineAi.Root;
        }
        // Fill the launcher's body row so the follow-up field and action bar anchor cleanly to the bottom edge.
        PluginSurface.Height = double.NaN;
        PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        SearchHint.Visibility = Visibility.Collapsed;
        DividerTop.Visibility = Visibility.Visible;
        DividerBottom.Visibility = Footer.Visibility = Visibility.Collapsed;
        Reframe(ContentNow());
        return true;
    }

    // The keys of the search field while the inline view shows; true when one was the view's.
    private bool InlineAiKey(KeyRoutedEventArgs e, bool control)
    {
        if (!InlineAiNow() || _session is { Composing: true })
        {
            return false;
        }
        var view = _inlineAi!;
        switch (e.Key)
        {
            case VirtualKey.Enter when control:
                e.Handled = true;
                view.ContinueInChat();
                return true;
            case VirtualKey.Enter:
                e.Handled = true;
                var typed = Query.Text.StartsWith(AiPrefix, StringComparison.Ordinal) ? Query.Text[AiPrefix.Length..] : Query.Text;
                if (view.HasReply && (typed.Trim().Length == 0 || typed.Trim() == view.LastPrompt))
                {
                    view.Paste();
                }
                else
                {
                    _ = view.Ask(typed);
                }
                return true;
            case VirtualKey.C when control && Query.SelectionLength == 0 && view.HasReply:
                e.Handled = true;
                view.Copy();
                return true;
            case VirtualKey.Escape:
                e.Handled = true;
                if (view.IsActive)
                {
                    view.Stop();
                }
                else
                {
                    CloseInlineAi(clearField: true);
                }
                return true;
            default:
                return false;
        }
    }
}
