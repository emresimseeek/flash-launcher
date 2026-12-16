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
/// The Selection AI palette: a compact window over the app whose text is selected, showing that text, an
/// instruction field that also filters the presets, the presets as one-keystroke pills (1 to 9 while the field is
/// empty), Translate with the recent languages, the answer streaming in place, and Replace, Insert Below, Copy,
/// Retry and Chat. Replace and Insert Below use the core's cleaned answer and paste over the selection once the
/// palette is out of the way. Esc stops an answer, then closes. Every metric and brush is a token.
/// </summary>
internal sealed partial class AiSelectionPaletteWindow : Window
{
    private readonly AiController _ai;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly TextBox _input;
    private readonly TextBlock _preview = NotesLook.Line("", "SettingsBody", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
    private readonly TextBlock _meta = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
    private readonly Grid _presets = new() { ColumnSpacing = FlashTokens.Space.Xs, RowSpacing = FlashTokens.Space.Xs };
    private readonly StackPanel _languages = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, Visibility = Visibility.Collapsed };
    private readonly Border _replySlot = new();
    private readonly ScrollViewer _replyScroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
    private readonly StackPanel _actions = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly ContentControl _pill = new() { IsTabStop = false };
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush");
    private AiSelectionPalette? _palette;
    private AiLook.LiveReply? _reply;
    private bool _translating;
    private bool _isClosing;
    private IReadOnlyList<string> _recent = AiSelectionPalette.DefaultLanguages;

    /// <summary>Raised with the text to paste over the selection (the app brings the source app back first).</summary>
    public event Action<string>? ReplaceRequested;

    /// <summary>Raised with the chat the exchange moved to.</summary>
    public event Action<string>? ChatRequested;

    public AiSelectionPaletteWindow(AiController ai, string? appearance)
    {
        _ai = ai;
        Title = "Flash Selection AI";
        _input = NotesLook.Field("flash.ai.selection.input", "Type an instruction, or pick a preset…", NotesLook.PillHeight);
        _input.TextChanged += (_, _) => RenderPresets();
        _input.PreviewKeyDown += OnInputKey;
        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Ai.SelectionPaletteWidth, FlashTokens.Ai.SelectionPaletteMaxHeight + FlashTokens.Notes.ToolbarHeight + FlashTokens.Notes.ToolbarHeight,
            IsResizable: false, FlashTokens.Ai.SelectionPaletteWidth, FlashTokens.Ai.SelectionPaletteMaxHeight));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
        }
        _root.PreviewKeyDown += OnWindowKey;
        _ai.StreamChanged += OnStreamChanged;
        AppWindow.Closing += OnClosing;
    }

    /// <summary>Whether the palette is on screen.</summary>
    public bool IsShown => AppWindow.IsVisible;

    /// <summary>The languages Translate offered last, for the next palette.</summary>
    public IReadOnlyList<string> RecentLanguages => _palette?.RecentLanguages ?? _recent;

    /// <summary>Shows the palette over <paramref name="selection"/> from <paramref name="frontApp"/>.</summary>
    public void ShowFor(string selection, string frontApp, IReadOnlyList<string> recentLanguages)
    {
        _recent = recentLanguages;
        _palette = new AiSelectionPalette(_ai, selection, recentLanguages) { FrontApp = frontApp };
        _preview.Text = _palette.PreviewLine();
        _meta.Text = frontApp.Length > 0 ? $"{_palette.WordCount} words · {frontApp}" : $"{_palette.WordCount} words";
        _input.Text = "";
        _translating = false;
        _reply = null;
        _replySlot.Child = null;
        _replyScroll.Visibility = Visibility.Collapsed;
        _status.Text = "";
        RenderPill();
        RenderPresets();
        RenderLanguages();
        RenderActions();
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
        _ = DispatcherQueue.TryEnqueue(() => _ = _input.Focus(FocusState.Programmatic));
    }

    /// <summary>Runs <paramref name="preset"/> at once (a custom preset whose output replaces the selection).</summary>
    public bool RunPreset(AiCommand preset)
    {
        Trigger(preset);
        return _palette?.StreamId > 0;
    }

    /// <summary>Applies the appearance setting.</summary>
    public void ApplyAppearance(string? appearance) => WindowGlue.ApplyAppearance(_root, appearance);

    /// <summary>Closes the window for good (shutdown).</summary>
    public void ForceClose()
    {
        _isClosing = true;
        _ai.StreamChanged -= OnStreamChanged;
        Close();
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        _root.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, FlashTokens.Space.M);
        _root.RowSpacing = FlashTokens.Space.S;
        AutomationProperties.SetAutomationId(_root, "flash.ai.selection");
        foreach (var height in new[] { new GridLength(FlashTokens.Notes.ToolbarHeight), GridLength.Auto, GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
        {
            _root.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        var title = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        title.Children.Add(AiLook.AiMark(FlashTokens.Ai.AvatarSize, FlashTokens.Icon.Semantic.TelemetrySize));
        title.Children.Add(NotesLook.Line("Selection AI", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
        title.Children.Add(_meta);
        var top = new Grid { ColumnSpacing = FlashTokens.Space.S };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _drag.Background = NotesLook.Brush("FlashBgWindowBrush");
        _pill.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_drag, 1);
        Grid.SetColumn(_pill, 2);
        top.Children.Add(title);
        top.Children.Add(_drag);
        top.Children.Add(_pill);
        _root.Loaded += (_, _) =>
        {
            var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
            top.Margin = new Thickness(0, 0, AppWindow.TitleBar.RightInset / scale, 0);
        };

        var quote = new Border
        {
            BorderBrush = NotesLook.Brush("FlashAccentFillBrush"),
            BorderThickness = new Thickness(FlashTokens.Page.QuoteBarWidth, 0, 0, 0),
            Padding = new Thickness(FlashTokens.Space.S, 0, 0, 0),
            Child = _preview,
        };
        AutomationProperties.SetAutomationId(quote, "flash.ai.selection.preview");
        // Three equal columns keep every preset pill whole inside the palette without mid-word right-edge clipping.
        for (var col = 0; col < 3; col++)
        {
            _presets.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }
        _replyScroll.Content = _replySlot;
        _replyScroll.MaxHeight = FlashTokens.Settings.EditorMaxHeight;
        var bottom = new Grid { ColumnSpacing = FlashTokens.Space.S };
        bottom.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bottom.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _status.VerticalAlignment = VerticalAlignment.Center;
        _actions.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_actions, 1);
        bottom.Children.Add(_status);
        bottom.Children.Add(_actions);

        FrameworkElement[] rows = [top, quote, _input, _presets, _languages, _replyScroll, bottom];
        for (var i = 0; i < rows.Length; i++)
        {
            Grid.SetRow(rows[i], i);
            _root.Children.Add(rows[i]);
        }
        return _root;
    }

    private void RenderPill()
    {
        if (_palette is not { } palette)
        {
            return;
        }
        var (provider, model) = palette.ModelOverride.Provider.Length > 0 ? palette.ModelOverride : _ai.QuickRoute();
        _pill.Content = AiLook.ModelPill(_ai.Current, provider, model, (p, m) =>
        {
            palette.ModelOverride = (p, m);
            RenderPill();
        }, "flash.ai.selection.model");
    }

    private void RenderPresets()
    {
        _presets.Children.Clear();
        _presets.RowDefinitions.Clear();
        if (_palette is not { } palette)
        {
            return;
        }
        const int columns = 3;
        var shown = palette.Filter(_input.Text).Take(9).ToList();
        for (var i = 0; i < shown.Count; i++)
        {
            if (i % columns == 0)
            {
                _presets.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            var preset = shown[i];
            var number = (i + 1).ToString(System.Globalization.CultureInfo.InvariantCulture);
            var face = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
            face.Children.Add(SettingsUi.Keycaps(new[] { number }));
            var label = NotesLook.Line(ShortTitle(preset), "SettingsBody", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush");
            label.TextTrimming = TextTrimming.CharacterEllipsis;
            face.Children.Add(label);
            var pill = NotesLook.Pill($"flash.ai.selection.preset.{i}", $"{preset.Title}, {number}", () => Trigger(preset));
            pill.HorizontalAlignment = HorizontalAlignment.Stretch;
            pill.HorizontalContentAlignment = HorizontalAlignment.Left;
            pill.Content = face;
            NotesLook.Paint(pill, isActive: false, "FlashFillControlBrush");
            Grid.SetRow(pill, i / columns);
            Grid.SetColumn(pill, i % columns);
            _presets.Children.Add(pill);
        }
    }

    // The built-in titles read as the Mac's one-word pills ("Fix Grammar", "Make Concise").
    private static string ShortTitle(AiCommand preset) => preset.Id switch
    {
        "builtin.fix_spelling" => "Fix Grammar",
        "builtin.improve_writing" => "Improve",
        "builtin.professional_tone" => "Professional",
        "builtin.friendly_tone" => "Friendly",
        "builtin.explain_simply" => "Explain",
        _ => preset.Title,
    };

    private void RenderLanguages()
    {
        _languages.Children.Clear();
        _languages.Visibility = _translating ? Visibility.Visible : Visibility.Collapsed;
        if (!_translating || _palette is not { } palette)
        {
            return;
        }
        _languages.Children.Add(NotesLook.Line("Translate to", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        foreach (var language in palette.RecentLanguages)
        {
            var pill = NotesLook.Pill($"flash.ai.selection.language.{language}", $"Translate to {language}", () => Translate(language));
            pill.Content = NotesLook.Face(Symbol.Globe, language, "FlashTextPrimaryBrush");
            NotesLook.Paint(pill, isActive: false, "FlashFillControlBrush");
            _languages.Children.Add(pill);
        }
    }

    private void Trigger(AiCommand preset)
    {
        if (preset.Id == AiSelectionPalette.TranslateId)
        {
            _translating = true;
            _input.Text = "";
            _input.PlaceholderText = "Type a language, then Enter";
            RenderLanguages();
            _ = _input.Focus(FocusState.Programmatic);
            return;
        }
        if (_palette?.RunPreset(preset) == true)
        {
            Started();
        }
    }

    private void Translate(string language)
    {
        if (_palette?.Translate(language) == true)
        {
            _translating = false;
            _input.PlaceholderText = "Type an instruction, or pick a preset…";
            RenderLanguages();
            Started();
        }
    }

    private void Submit()
    {
        if (_palette is not { } palette)
        {
            return;
        }
        var typed = _input.Text.Trim();
        if (_translating)
        {
            Translate(typed);
            return;
        }
        if (typed.Length == 0)
        {
            if (palette.HasResult)
            {
                Replace();
            }
            else if (palette.Filter("").FirstOrDefault() is { } first)
            {
                Trigger(first);
            }
            return;
        }
        if (palette.Exact(typed) is { } exact)
        {
            Trigger(exact);
            return;
        }
        if (palette.RunInstruction(typed))
        {
            Started();
        }
    }

    private void Started()
    {
        _input.Text = "";
        _reply = new AiLook.LiveReply("", code => _ai.Copy(code), "flash.ai.selection.answer");
        _replySlot.Child = _reply.Root;
        _replyScroll.Visibility = Visibility.Visible;
        OnStreamChangedNow();
    }

    private void RenderActions()
    {
        _actions.Children.Clear();
        if (_palette is not { } palette)
        {
            return;
        }
        var done = palette.HasResult;
        if (palette.IsActive)
        {
            _actions.Children.Add(Action("flash.ai.selection.stop", Symbol.Stop, "Stop", palette.Stop, primary: false));
            return;
        }
        if (!done)
        {
            if (palette.StreamId != 0 && palette.Reply.IsFinished)
            {
                // A failed or stopped answer can be asked again.
                _actions.Children.Add(Action("flash.ai.selection.retry", Symbol.Refresh, "Retry", () =>
                {
                    if (palette.Retry())
                    {
                        Started();
                    }
                }, primary: true));
            }
            return;
        }
        _actions.Children.Add(Action("flash.ai.selection.replace", Symbol.Accept, "Replace", Replace, primary: true));
        _actions.Children.Add(Action("flash.ai.selection.insert", Symbol.Add, "Insert Below", InsertBelow, primary: false));
        _actions.Children.Add(Action("flash.ai.selection.copy", Symbol.Copy, "Copy Result", () => _ai.Copy(palette.Result()), primary: false));
        _actions.Children.Add(Action("flash.ai.selection.retry", Symbol.Refresh, "Retry", () =>
        {
            if (palette.Retry())
            {
                Started();
            }
        }, primary: false));
        _actions.Children.Add(Action("flash.ai.selection.chat", Symbol.Message, "Chat", () =>
        {
            if (_ai.PromoteQuickToChat() is { } chat)
            {
                AppWindow.Hide();
                ChatRequested?.Invoke(chat.Id);
            }
        }, primary: false));
    }

    private static Button Action(string automationId, Symbol symbol, string title, Action click, bool primary)
    {
        var button = NotesLook.Pill(automationId, title, click);
        button.Content = NotesLook.Face(symbol, title, primary ? "FlashAccentOnFillBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(button, isActive: false, primary ? "FlashAccentFillBrush" : "FlashFillControlBrush");
        return button;
    }

    private void Replace() => Deliver(_palette?.Result() ?? "");

    private void InsertBelow() => Deliver(_palette?.InsertedBelow() ?? "");

    // The palette steps aside so the source app (with its selection) is in front for the paste.
    private void Deliver(string text)
    {
        if (text.Length == 0)
        {
            return;
        }
        AppWindow.Hide();
        ReplaceRequested?.Invoke(text);
    }

    private void OnStreamChanged() => DispatcherQueue.TryEnqueue(OnStreamChangedNow);

    private void OnStreamChangedNow()
    {
        if (_isClosing || _palette is not { StreamId: > 0 } palette || _reply is null)
        {
            return;
        }
        var stream = palette.Reply;
        if (stream.Model.Length > 0)
        {
            _reply.SetModel(AiValues.IsCliProvider(stream.Provider) ? AiValues.CliDisplayName(stream.Provider) : stream.Model);
        }
        _reply.Update(stream.Text, stream.IsStreaming);
        _reply.FailFrom(stream);
        _status.Text = stream.IsFinished ? AiValues.StatusLine(stream) : "";
        RenderActions();
        _ = _replyScroll.ChangeView(null, _replyScroll.ScrollableHeight, null, disableAnimation: true);
    }

    // With the field empty, 1 to 9 run a preset at once; Enter submits what is typed (or replaces a finished answer).
    private void OnInputKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            e.Handled = true;
            Submit();
            return;
        }
        if (_input.Text.Length == 0 && !_translating && e.Key is >= VirtualKey.Number1 and <= VirtualKey.Number9
            && !IsDown(VirtualKey.Control) && !IsDown(VirtualKey.Shift))
        {
            var index = e.Key - VirtualKey.Number1;
            if (_palette?.Filter("") is { } presets && index < presets.Count)
            {
                e.Handled = true;
                Trigger(presets[index]);
            }
        }
    }

    private void OnWindowKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key != VirtualKey.Escape)
        {
            return;
        }
        e.Handled = true;
        if (_palette is { IsActive: true } palette)
        {
            palette.Stop();
            return;
        }
        if (_translating)
        {
            _translating = false;
            RenderLanguages();
            return;
        }
        AppWindow.Hide();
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
