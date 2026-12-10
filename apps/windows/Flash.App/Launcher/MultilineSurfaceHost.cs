using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;

namespace Flash.App.Launcher;

/// <summary>
/// The multiline plugin surface: a bar with the source the plugin reports and the target it offers, the text
/// pane (a field of several lines with its counter and a way to clear it), and the result pane with the first
/// row's title, its route line and a second row's title. The window owns the keys; this owns the field's
/// limit, so neither typing, a drop nor a paste can take it past what the plugin may receive.
/// </summary>
internal sealed class MultilineSurfaceHost
{
    private readonly PartGrid _bar;
    private readonly Border _barDivider;
    private readonly TextBlock _source;
    private readonly TextBlock _arrow;
    private readonly TextBlock _pickerLabel;
    private readonly ComboBox _picker;
    private readonly TextBlock _counter;
    private readonly Button _clear;
    private readonly TextBlock _output;
    private readonly TextBlock _secondary;
    private readonly TextBlock _route;
    private readonly List<string> _optionValues = [];
    private bool _updatingPicker;
    private bool _redoing;

    public MultilineSurfaceHost()
    {
        _source = Text("MultilineBarTextStyle", "flash.multiline.source");
        _arrow = Text("MultilineBarArrowStyle", null);
        _arrow.Text = "→";
        _pickerLabel = Text("MultilineBarTextStyle", null);
        _picker = new ComboBox
        {
            MinWidth = FlashTokens.RichUi.FilterMinWidth,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_picker, "flash.multiline.target");
        _picker.SelectionChanged += (_, _) =>
        {
            var index = _picker.SelectedIndex;
            if (_updatingPicker || index < 0 || index >= _optionValues.Count)
            {
                return;
            }
            FilterSelected?.Invoke(_optionValues[index]);
        };
        // A choice leaves focus on the picker; typing goes on in the field. The drop-down is a popup that is still
        // closing when this runs, so the field takes focus once it is gone.
        _picker.DropDownClosed += (_, _) => FocusSoon();

        var barRow = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
            VerticalAlignment = VerticalAlignment.Center,
            Children = { _source, _arrow, _pickerLabel, _picker },
        };
        _bar = new PartGrid
        {
            Height = FlashTokens.Launcher.FooterHeight,
            Padding = new Thickness(FlashTokens.Launcher.ContentInset, 0, FlashTokens.Launcher.ContentInset, 0),
            Children = { barRow },
        };
        AutomationProperties.SetAutomationId(_bar, "flash.multiline.bar");
        _barDivider = Divider(horizontal: true);

        Editor = new TextBox
        {
            Style = SettingsUi.StyleOf("MultilineEditorStyle"),
            PlaceholderText = "Type or paste text…",
            VerticalAlignment = VerticalAlignment.Stretch,
        };
        AutomationProperties.SetAutomationId(Editor, "flash.multiline.editor");
        AutomationProperties.SetName(Editor, EditorName(""));
        Editor.Paste += OnPaste;
        Editor.BeforeTextChanging += OnBeforeTextChanging;
        Editor.TextCompositionEnded += (_, _) => CapAfterComposition();
        Editor.TextChanged += (_, _) =>
        {
            ShowCounter();
            TextEdited?.Invoke(MultilineQuery.Normalize(Editor.Text));
        };

        _counter = Text("MultilineMetaStyle", "flash.multiline.counter");
        _clear = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Content = "Clear",
            FontSize = FlashTokens.Font.Size.Footer,
            Padding = new Thickness(LauncherLayout.FooterButtonPadding, 0, LauncherLayout.FooterButtonPadding, 0),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_clear, "flash.multiline.clear");
        AutomationProperties.SetName(_clear, "Clear text");
        // Esc clears from the keyboard; a tab stop here would only be a place the launcher's keys do not reach.
        _clear.IsTabStop = false;
        _clear.Click += (_, _) =>
        {
            Editor.Text = "";
            FocusEditor();
        };
        var sourceFoot = new Grid { ColumnSpacing = FlashTokens.Space.S };
        sourceFoot.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        sourceFoot.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        sourceFoot.Children.Add(_counter);
        Grid.SetColumn(_clear, 1);
        sourceFoot.Children.Add(_clear);
        // The foot keeps the button's height with or without it, so the field never jumps as text comes and goes.
        sourceFoot.MinHeight = FlashTokens.Launcher.FooterButtonHeight;
        var sourcePane = Pane("Text", Editor, sourceFoot);

        _output = Text("MultilineOutputStyle", "flash.multiline.output");
        // A result lands while the caret stays in the text pane, so a screen reader hears it without moving there.
        AutomationProperties.SetLiveSetting(_output, AutomationLiveSetting.Polite);
        _secondary = Text("MultilineSecondaryStyle", "flash.multiline.secondary");
        var outputScroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = new StackPanel { Spacing = FlashTokens.Space.S, Children = { _output, _secondary } },
        };
        _route = Text("MultilineMetaStyle", "flash.multiline.route");
        var resultFoot = new Grid { MinHeight = FlashTokens.Launcher.FooterButtonHeight, Children = { _route } };
        var resultPane = Pane("Result", outputScroll, resultFoot);

        var panes = new Grid();
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        panes.Children.Add(sourcePane);
        var split = Divider(horizontal: false);
        Grid.SetColumn(split, 1);
        panes.Children.Add(split);
        Grid.SetColumn(resultPane, 2);
        panes.Children.Add(resultPane);

        Root = new PartGrid();
        Root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Root.Children.Add(_bar);
        Grid.SetRow(_barDivider, 1);
        Root.Children.Add(_barDivider);
        Grid.SetRow(panes, 2);
        Root.Children.Add(panes);
        AutomationProperties.SetAutomationId(Root, "flash.multiline");
        ShowCounter();
    }

    /// <summary>The surface, for the launcher's plugin slot.</summary>
    public PartGrid Root { get; }

    /// <summary>The text field; the window routes its keys and input-method events.</summary>
    public TextBox Editor { get; }

    /// <summary>The field's text changed, with line breaks as line feeds.</summary>
    public event Action<string>? TextEdited;

    /// <summary>A target was chosen in the bar: the filter option's value.</summary>
    public event Action<string>? FilterSelected;

    /// <summary>
    /// Whether the field's edits belong elsewhere for now (the actions panel filters with them) or to an input
    /// method mid-composition; the limit's redo then stays out of the way.
    /// </summary>
    public Func<bool>? HoldsEdits { get; set; }

    /// <summary>Whether the target picker's drop-down is open; it keeps its own keys then.</summary>
    public bool PickerOpen => _picker.IsDropDownOpen;

    /// <summary>
    /// Whether the keyboard focus is anywhere on the surface: the field, the picker (open or not), the result's
    /// selectable text or the button.
    /// </summary>
    public bool HasFocusWithin()
    {
        if (_picker.IsDropDownOpen)
        {
            return true;
        }
        if (Root.XamlRoot is not { } root)
        {
            return false;
        }
        for (var at = FocusManager.GetFocusedElement(root) as DependencyObject; at is not null; at = VisualTreeHelper.GetParent(at))
        {
            if (ReferenceEquals(at, Root))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>Names the field for a screen reader after the plugin it sends its text to.</summary>
    public void NameFor(string plugin) => AutomationProperties.SetName(Editor, EditorName(plugin));

    private static string EditorName(string plugin) => plugin.Length > 0 ? $"Text to send to {plugin}" : "Text to send";

    /// <summary>
    /// Shows <paramref name="model"/>. The field takes <paramref name="text"/> only when <paramref name="syncText"/>
    /// is set (the surface appeared, or the scope began again): otherwise the field leads and the session follows,
    /// and writing the session's text back could undo a keystroke whose change event has not run yet.
    /// </summary>
    public void Show(MultilineSurfaceModel model, string text, bool syncText)
    {
        if (syncText && MultilineQuery.Normalize(Editor.Text) != text)
        {
            Editor.Text = MultilineQuery.Cap(text);
            Editor.Select(Editor.Text.Length, 0);
        }

        var hasSource = model.SourceLabel.Length > 0;
        _source.Text = model.SourceLabel;
        _source.Visibility = _arrow.Visibility = hasSource ? Visibility.Visible : Visibility.Collapsed;
        // Without a source to point from, the picker's own name says what it chooses.
        _pickerLabel.Text = model.PickerLabel;
        _pickerLabel.Visibility = !hasSource && model.PickerLabel.Length > 0 && model.ShowsPicker ? Visibility.Visible : Visibility.Collapsed;
        ShowPicker(model);
        var bar = hasSource || model.ShowsPicker;
        _bar.Visibility = _barDivider.Visibility = bar ? Visibility.Visible : Visibility.Collapsed;

        _output.Style = SettingsUi.StyleOf(model.HasOutput ? "MultilineOutputStyle" : "MultilineOutputHintStyle");
        var output = model.HasOutput ? model.Output : model.OutputHint;
        var announce = model.HasOutput && output != _output.Text;
        _output.Text = output;
        _secondary.Text = model.Secondary;
        _secondary.Visibility = model.Secondary.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _route.Text = model.Route;
        if (announce && FrameworkElementAutomationPeer.FromElement(_output) is { } peer)
        {
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }

    /// <summary>Puts the caret in the field; false when the window could not take focus yet.</summary>
    public bool FocusEditor() => Editor.Focus(FocusState.Programmatic);

    /// <summary>
    /// Puts the caret in the field once it can take it: a field just put in the tree takes no focus until it is
    /// loaded, and one behind a closing popup only after the popup is gone.
    /// </summary>
    public void FocusSoon()
    {
        if (!Editor.IsLoaded)
        {
            Editor.Loaded -= FocusOnLoad;
            Editor.Loaded += FocusOnLoad;
            return;
        }
        _ = Editor.DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => FocusEditor());
    }

    private void FocusOnLoad(object sender, RoutedEventArgs e)
    {
        Editor.Loaded -= FocusOnLoad;
        _ = FocusEditor();
    }

    /// <summary>Forgets the field's text, for a panel that starts over.</summary>
    public void Reset()
    {
        Editor.Text = "";
        Editor.ClearUndoRedoHistory();
    }

    private void ShowPicker(MultilineSurfaceModel model)
    {
        if (!model.ShowsPicker)
        {
            _picker.Visibility = Visibility.Collapsed;
            _optionValues.Clear();
            _picker.Items.Clear();
            return;
        }
        _picker.Visibility = Visibility.Visible;
        AutomationProperties.SetName(_picker, model.PickerLabel.Length > 0 ? model.PickerLabel : "Target");
        _updatingPicker = true;
        try
        {
            // Rebuilt only when the choices change: every keystroke brings a new block, and rebuilding the items
            // under an open drop-down would close it.
            if (!_optionValues.SequenceEqual(model.Options.Select(o => o.Value)))
            {
                _picker.Items.Clear();
                _optionValues.Clear();
                foreach (var option in model.Options)
                {
                    _picker.Items.Add(option.Title);
                    _optionValues.Add(option.Value);
                }
            }
            if (_picker.SelectedIndex != model.SelectedOption)
            {
                _picker.SelectedIndex = model.SelectedOption;
            }
        }
        finally
        {
            _updatingPicker = false;
        }
    }

    private void ShowCounter()
    {
        _counter.Text = MultilineQuery.Counter(Editor.Text);
        _clear.Visibility = Editor.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    // The clipboard is read here rather than by the field, so a huge clipboard is cut before the field holds it.
    // Nothing a paste meets (a clipboard another app holds, a format that fails to convert) may end the app: an
    // async void handler's exception would reach the dispatcher uncaught.
    private async void OnPaste(object sender, TextControlPasteEventArgs e)
    {
        e.Handled = true;
        try
        {
            var view = Clipboard.GetContent();
            if (!view.Contains(StandardDataFormats.Text))
            {
                return;
            }
            var text = await view.GetTextAsync();
            // Read after the wait: the caret may have moved while the clipboard answered.
            var start = Editor.SelectionStart;
            var edit = MultilineQuery.Insert(Editor.Text, start, Editor.SelectionLength, MultilineQuery.PasteText(text));
            Editor.SelectedText = edit.Inserted;
            Editor.Select(start + edit.Inserted.Length, 0);
        }
        catch (Exception ex)
        {
            AppLog.Info($"multiline paste dropped type={ex.GetType().Name} hr=0x{ex.HResult:X8}");
        }
    }

    // An input method's text is not refused mid-composition, which would leave the composition stranded; what
    // it left past the limit is cut once it ended.
    private void CapAfterComposition()
    {
        _ = Editor.DispatcherQueue.TryEnqueue(() =>
        {
            if (!MultilineQuery.IsOver(MultilineQuery.Normalize(Editor.Text)) || HoldsEdits?.Invoke() == true)
            {
                return;
            }
            _redoing = true;
            try
            {
                Editor.Text = MultilineQuery.Cap(Editor.Text);
                Editor.Select(Editor.Text.Length, 0);
            }
            finally
            {
                _redoing = false;
            }
        });
    }

    // Anything else that would take the field past the limit (typing, a drop, an input method) is refused and
    // redone with only what has room, after the field has finished the change it refused.
    private void OnBeforeTextChanging(TextBox sender, TextBoxBeforeTextChangingEventArgs e)
    {
        if (e.Cancel || _redoing || HoldsEdits?.Invoke() == true || !MultilineQuery.IsOver(e.NewText))
        {
            return;
        }
        var old = sender.Text;
        var edit = MultilineQuery.Fit(old, e.NewText);
        e.Cancel = true;
        if (edit.Text == old)
        {
            return;
        }
        var start = edit.Caret - edit.Inserted.Length;
        var replaced = old.Length - (edit.Text.Length - edit.Inserted.Length);
        _ = sender.DispatcherQueue.TryEnqueue(() =>
        {
            if (sender.Text != old || HoldsEdits?.Invoke() == true)
            {
                return;
            }
            _redoing = true;
            try
            {
                sender.Select(start, replaced);
                sender.SelectedText = edit.Inserted;
                sender.Select(edit.Caret, 0);
            }
            finally
            {
                _redoing = false;
            }
        });
    }

    private static TextBlock Text(string style, string? automationId)
    {
        var block = new TextBlock { Style = SettingsUi.StyleOf(style) };
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(block, automationId);
        }
        return block;
    }

    private static Border Divider(bool horizontal)
    {
        var line = new Border { Style = SettingsUi.StyleOf("MultilineDividerStyle") };
        if (horizontal)
        {
            line.Height = FlashTokens.Launcher.DividerWidth;
        }
        else
        {
            line.Width = FlashTokens.Launcher.DividerWidth;
        }
        return line;
    }

    // A pane: its label, its body filling the room left, and a foot line under the body.
    private static Grid Pane(string label, FrameworkElement body, FrameworkElement foot)
    {
        var pane = new Grid
        {
            Padding = new Thickness(FlashTokens.Launcher.ContentInset),
            RowSpacing = FlashTokens.Space.S,
        };
        pane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        pane.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        pane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var heading = Text("MultilinePaneLabelStyle", null);
        heading.Text = label;
        pane.Children.Add(heading);
        Grid.SetRow(body, 1);
        pane.Children.Add(body);
        Grid.SetRow(foot, 2);
        pane.Children.Add(foot);
        return pane;
    }
}
