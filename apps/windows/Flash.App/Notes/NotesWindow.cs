using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Notes;
using Flash.Kit.Support;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.Windows.Storage.Pickers;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.Notes;

/// <summary>
/// The floating Markdown Notes &amp; Tasks window, the Mac's layout built in code: a toolbar (sidebar toggle,
/// Notes/Tasks tabs, note actions, Always on Top), a status banner, the notes split view or the tasks pane, and
/// a footer with the save state and the keyboard hint. Every key the Mac binds is read before the focused field.
/// </summary>
internal sealed partial class NotesWindow : Window
{
    private readonly NotesWindowModel _model;
    private readonly OverlappedPresenter _presenter;
    private readonly Grid _root = new();
    private readonly Grid _toolbar = new();
    private readonly Border _drag = new();
    private readonly Button _sidebarButton;
    private readonly StackPanel _tabs = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly StackPanel _noteActions = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
    private readonly Button _newButton;
    private readonly Button _previewButton;
    private readonly Button _exportButton;
    private readonly Button _pinWindowButton;
    private readonly Grid _banner = new();
    private readonly TextBlock _bannerText = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
    private readonly Border _bannerLine = NotesLook.Hairline(isVertical: false);
    private readonly ContentControl _body = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch, IsTabStop = false };
    private readonly Grid _footer = new();
    private readonly StackPanel _footerLead = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
    private readonly TextBlock _footerHint = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush");
    private readonly IKeyValueStore _frames;
    private bool _isClosing;
    private bool _isComposing;
    private double _minimumScale;
    private NotesTab? _drawnTab;

    // The Mac window's frame autosave name, kept as the store key so both apps name the frame alike.
    private const string FrameName = "FlashNotesWindow";

    /// <summary>Raised after the user closed the window (not on a shutdown close).</summary>
    public event Action? Dismissed;

    public NotesWindow(NotesWindowModel model, string? appearance, IKeyValueStore frames)
    {
        _model = model;
        _frames = frames;
        Title = "Flash Notes & Tasks";
        _sidebarButton = NotesLook.Pill("flash.notes.toggle-sidebar", "Toggle Sidebar (Ctrl+\\)", () => _model.SetSidebarVisible(!_model.IsSidebarVisible));
        _newButton = NotesLook.Pill("flash.notes.new", "New Note (Ctrl+N)", () => FocusField(NotesKeys.New(_model)));
        _previewButton = NotesLook.Pill("flash.notes.toggle-preview", "Toggle Preview (Ctrl+P)", () => FocusField(NotesKeys.Run(NotesCommand.TogglePreview, _model)));
        _exportButton = NotesLook.Pill("flash.notes.export-md", "Export Markdown (Ctrl+Shift+E)", () => _ = _model.ExportSelectedNoteAsync());
        _pinWindowButton = NotesLook.Pill("flash.notes.always-on-top", "Always on Top (Ctrl+Shift+T)", _model.ToggleAlwaysOnTop);
        _shareButton = NotesLook.Pill("flash.notes.hide-when-sharing", "Hide While Screen Sharing", () => _model.SetHideWhenSharing(!_model.HideWhenSharing));
        BuildNotesParts();
        BuildTasksParts();
        WatchComposition(_search, _title, _editor, _quickAdd);
        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        // As on the Mac, the opening size is also the smallest: the window never shrinks below its token size.
        _presenter = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Notes.WindowWidth, FlashTokens.Notes.WindowHeight, IsResizable: true, FlashTokens.Notes.WindowWidth, FlashTokens.Notes.WindowHeight));
        RestoreFrame();
        _presenter.IsAlwaysOnTop = _model.IsAlwaysOnTop;
        _root.PreviewKeyDown += OnPreviewKeyDown;
        _root.Loaded += (_, _) =>
        {
            FitCaptionButtons();
            FollowScale();
        };
        _model.Changed += Render;
        _model.AlwaysOnTopChanged += isOn => _presenter.IsAlwaysOnTop = isOn;
        AppWindow.Closing += OnClosing;
        Render();
    }

    /// <summary>Puts the keyboard where the window opens: an untouched new note's title, else the tab's field.</summary>
    public void FocusInitial() => FocusField(NotesKeys.InitialFocus(_model));

    /// <summary>Applies the appearance setting.</summary>
    public void ApplyAppearance(string? appearance) => WindowGlue.ApplyAppearance(_root, appearance);

    /// <summary>Closes the window without reporting it as the user's close (shutdown).</summary>
    public void ForceClose()
    {
        SaveFrame();
        _isClosing = true;
        StopFollowingScale();
        _model.Changed -= Render;
        Close();
    }

    /// <summary>Asks where to save <paramref name="markdown"/> and writes it there; false when cancelled or unwritable.</summary>
    public async Task<bool> SaveMarkdownAsync(string suggestedName, string markdown)
    {
        var picker = new FileSavePicker(AppWindow.Id) { SuggestedFileName = Path.GetFileNameWithoutExtension(suggestedName) };
        picker.FileTypeChoices.Add("Markdown", new List<string> { ".md" });
        try
        {
            if (await picker.PickSaveFileAsync() is not { Path: { Length: > 0 } path })
            {
                return false;
            }
            await File.WriteAllTextAsync(path, markdown);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            return false;
        }
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        AutomationProperties.SetAutomationId(_root, "flash.notes");
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
        {
            _root.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        Place(BuildToolbar(), 0);
        Place(NotesLook.Hairline(isVertical: false), 1);
        Place(BuildBanner(), 2);
        Place(_bannerLine, 3);
        Place(_body, 4);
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
        _toolbar.Height = FlashTokens.Notes.ToolbarHeight;
        _toolbar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0);
        _toolbar.ColumnSpacing = FlashTokens.Space.S;
        _toolbar.Background = NotesLook.Brush("FlashBgElevatedBrush");
        foreach (var width in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            _toolbar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        // Only the empty middle drags the window, so every pill stays clickable.
        _drag.Background = NotesLook.Brush("FlashBgElevatedBrush");
        var tabWell = new Border
        {
            Background = NotesLook.Brush("FlashBgCardBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.Xs),
            VerticalAlignment = VerticalAlignment.Center,
            Child = _tabs,
        };
        _noteActions.Children.Add(_newButton);
        _noteActions.Children.Add(_previewButton);
        _noteActions.Children.Add(_exportButton);
        UIElement[] parts = [_sidebarButton, tabWell, _drag, _noteActions, _shareButton, _pinWindowButton];
        for (var i = 0; i < parts.Length; i++)
        {
            Grid.SetColumn((FrameworkElement)parts[i], i);
            _toolbar.Children.Add(parts[i]);
        }
        return _toolbar;
    }

    // The caption buttons sit over the content's top right corner; the toolbar ends where they begin.
    private void FitCaptionButtons()
    {
        var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
        var inset = AppWindow.TitleBar.RightInset / scale;
        _toolbar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M + inset, 0);
    }

    private Grid BuildBanner()
    {
        _banner.Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs);
        _banner.Background = NotesLook.Brush("FlashBgCardBrush");
        _banner.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _banner.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var dismiss = NotesLook.Pill("flash.notes.status-dismiss", "Dismiss Status", _model.DismissStatus);
        dismiss.Content = NotesLook.Glyph(Symbol.Cancel, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        NotesLook.Paint(dismiss, isActive: false, "FlashBgCardBrush");
        Grid.SetColumn(dismiss, 1);
        _banner.Children.Add(_bannerText);
        _banner.Children.Add(dismiss);
        return _banner;
    }

    private Grid BuildFooter()
    {
        _footer.Height = NotesLook.FooterHeight;
        _footer.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0);
        _footer.Background = NotesLook.Brush("FlashBgElevatedBrush");
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _footerHint.HorizontalAlignment = HorizontalAlignment.Right;
        Grid.SetColumn(_footerHint, 1);
        _footer.Children.Add(_footerLead);
        _footer.Children.Add(_footerHint);
        return _footer;
    }

    private void Render()
    {
        if (_isClosing)
        {
            return;
        }
        var notes = _model.ActiveTab == NotesTab.Notes;
        _sidebarButton.Visibility = notes ? Visibility.Visible : Visibility.Collapsed;
        _sidebarButton.Content = NotesLook.Face(Symbol.DockLeft, null, _model.IsSidebarVisible ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_sidebarButton, isActive: false, _model.IsSidebarVisible ? "FlashFillControlBrush" : "FlashBgElevatedBrush");
        RenderTabs();
        RenderNoteActions(notes);
        var onTop = _model.IsAlwaysOnTop;
        _pinWindowButton.Content = NotesLook.Face(onTop ? Symbol.Pin : Symbol.UnPin, null, onTop ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_pinWindowButton, isActive: false, onTop ? "FlashFillSelectedBrush" : "FlashBgElevatedBrush");
        var tip = onTop ? "Always on Top: On (Ctrl+Shift+T)" : "Always on Top: Off (Ctrl+Shift+T)";
        ToolTipService.SetToolTip(_pinWindowButton, tip);
        AutomationProperties.SetName(_pinWindowButton, onTop ? "Unpin Window From Top" : "Pin Window Always on Top");
        RenderShareButton();
        var status = _model.StatusMessage;
        _banner.Visibility = _bannerLine.Visibility = string.IsNullOrEmpty(status) ? Visibility.Collapsed : Visibility.Visible;
        _bannerText.Text = status ?? "";
        _body.Content = notes ? RenderNotes() : RenderTasks();
        RenderFooter(notes);
    }

    // The pills are rebuilt only when the tab changes, not on every keystroke that redraws the window.
    private void RenderTabs()
    {
        if (_drawnTab == _model.ActiveTab)
        {
            return;
        }
        _drawnTab = _model.ActiveTab;
        _tabs.Children.Clear();
        foreach (var (tab, title) in new[] { (NotesTab.Notes, "Notes"), (NotesTab.Tasks, "Tasks") })
        {
            var isSelected = _model.ActiveTab == tab;
            var pill = NotesLook.Pill($"flash.notes.tab.{title.ToLowerInvariant()}", title, () =>
            {
                _model.ShowTab(tab);
                FocusField(NotesKeys.TabFocus(_model));
            });
            pill.Content = NotesLook.Line(title, isSelected ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer,
                isSelected ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(pill, isSelected, "FlashBgCardBrush");
            _tabs.Children.Add(pill);
        }
    }

    private void RenderNoteActions(bool notes)
    {
        var hasNote = notes && _model.SelectedNoteId is not null;
        _noteActions.Visibility = notes ? Visibility.Visible : Visibility.Collapsed;
        _newButton.Content = NotesLook.Face(Symbol.Edit, "New", "FlashTextSecondaryBrush");
        NotesLook.Paint(_newButton, isActive: false, "FlashFillControlBrush");
        var isPreview = _model.EditorMode == NoteEditorMode.Preview;
        _previewButton.Visibility = _exportButton.Visibility = hasNote ? Visibility.Visible : Visibility.Collapsed;
        _previewButton.Content = NotesLook.Face(isPreview ? Symbol.Edit : Symbol.View, isPreview ? "Edit" : "Preview",
            isPreview ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_previewButton, isPreview, "FlashFillControlBrush");
        _exportButton.Content = NotesLook.Face(Symbol.Share, "Export", "FlashTextSecondaryBrush");
        NotesLook.Paint(_exportButton, isActive: false, "FlashFillControlBrush");
    }

    private void RenderFooter(bool notes)
    {
        _footerLead.Children.Clear();
        if (notes && _model.SelectedNoteId is not null)
        {
            _footerLead.Children.Add(new Border
            {
                Width = NotesLook.DotSize,
                Height = NotesLook.DotSize,
                CornerRadius = new CornerRadius(NotesLook.DotSize),
                Background = NotesLook.Brush(_model.IsDirty ? "FlashStatusWarningBrush" : "FlashStatusSuccessBrush"),
                VerticalAlignment = VerticalAlignment.Center,
            });
            _footerLead.Children.Add(NotesLook.Line(_model.IsDirty ? "Saving…" : "Saved", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            _footerLead.Children.Add(NotesLook.Line("·", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            _footerLead.Children.Add(NotesLook.Line($"{_model.DraftWordCount} words · {_model.DraftCharCount} chars", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }
        else if (!notes)
        {
            _footerLead.Children.Add(NotesLook.Line($"{_model.FilteredTasks.Count} tasks", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }
        _footerHint.Text = notes ? NotesKeys.NotesHint : NotesKeys.TasksHint;
    }

    // An input method's Enter commits and its Esc cancels the text being composed; while one is open every key of
    // the window and its fields stays with it, as in the launcher's search field.
    private void WatchComposition(params TextBox[] boxes)
    {
        foreach (var box in boxes)
        {
            box.TextCompositionStarted += (_, _) => _isComposing = true;
            box.TextCompositionEnded += (_, _) => _isComposing = false;
        }
    }

    // Tunnelling, so the window's keys win over the focused field's own; anything else is left to the field.
    private void OnPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_isComposing)
        {
            return;
        }
        var control = IsDown(VirtualKey.Control);
        var shift = IsDown(VirtualKey.Shift);
        var alt = IsDown(VirtualKey.Menu);
        if (e.Key == VirtualKey.Escape && !control && !shift && !alt)
        {
            if (NotesKeys.Escape(_model, FocusedField()) is { } back)
            {
                FocusField(back);
                e.Handled = true;
            }
            return;
        }
        var chord = new NotesChord(KeyOf(e.Key), control, shift, alt);
        var command = NotesKeys.Decide(chord, FocusManager.GetFocusedElement(_root.XamlRoot) is TextBox { Text.Length: > 0 });
        if (command == NotesCommand.None)
        {
            return;
        }
        e.Handled = true;
        FocusField(NotesKeys.Run(command, _model));
    }

    private static NotesKey KeyOf(VirtualKey key) => key switch
    {
        VirtualKey.Number1 or VirtualKey.NumberPad1 => NotesKey.One,
        VirtualKey.Number2 or VirtualKey.NumberPad2 => NotesKey.Two,
        VirtualKey.N => NotesKey.N,
        VirtualKey.F => NotesKey.F,
        VirtualKey.P => NotesKey.P,
        VirtualKey.T => NotesKey.T,
        VirtualKey.E => NotesKey.E,
        VirtualKey.Up => NotesKey.Up,
        VirtualKey.Down => NotesKey.Down,
        VirtualKey.Enter => NotesKey.Enter,
        VirtualKey.Delete => NotesKey.Delete,
        // The OEM keys for \ [ ] on a US layout (VK_OEM_5, VK_OEM_4, VK_OEM_6), which VirtualKey does not name.
        (VirtualKey)0xDC => NotesKey.Backslash,
        (VirtualKey)0xDB => NotesKey.OpenBracket,
        (VirtualKey)0xDD => NotesKey.CloseBracket,
        _ => NotesKey.Other,
    };

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private NotesFocus FocusedField() => FocusManager.GetFocusedElement(_root.XamlRoot) switch
    {
        var f when ReferenceEquals(f, _search) => NotesFocus.Search,
        var f when ReferenceEquals(f, _title) => NotesFocus.Title,
        var f when ReferenceEquals(f, _editor) => NotesFocus.Editor,
        var f when ReferenceEquals(f, _quickAdd) => NotesFocus.QuickAdd,
        _ => NotesFocus.None,
    };

    private void FocusField(NotesFocus? where)
    {
        Control? target = where switch
        {
            NotesFocus.Search => _search,
            NotesFocus.Title => _title,
            NotesFocus.Editor => _editor,
            NotesFocus.QuickAdd => _quickAdd,
            _ => null,
        };
        // After the render that may have just put the field in the tree.
        _ = DispatcherQueue.TryEnqueue(() => _ = target?.Focus(FocusState.Programmatic));
    }

    // As on the Mac, a close saves the draft and lets go of the window and its model; the next open builds both.
    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isClosing)
        {
            return;
        }
        _isClosing = true;
        SaveFrame();
        StopFollowingScale();
        _model.Changed -= Render;
        _model.FlushAutosave();
        Dismissed?.Invoke();
    }

    // The Mac keeps this window's frame under its autosave name; a frame from a screen that is gone or smaller now
    // is pulled inside the work area nearest to it, and with none kept the window stays centred where it opened.
    // The move comes first so a monitor of another scale rescales the window before the size is set for it.
    private void RestoreFrame()
    {
        if (WindowFrameMemory.Load(_frames, FrameName) is not { } saved)
        {
            return;
        }
        var stored = new RectInt32(saved.Frame.X, saved.Frame.Y, saved.Frame.Width, saved.Frame.Height);
        var work = DisplayArea.GetFromRect(stored, DisplayAreaFallback.Nearest).WorkArea;
        var (_, scale) = WindowGlue.MonitorAt(work.X + (work.Width / 2), work.Y + (work.Height / 2));
        var placed = WindowFrameMemory.Place(
            saved,
            new MonitorArea(new PixelRect(work.X, work.Y, work.Width, work.Height), scale),
            new LogicalSize(FlashTokens.Notes.WindowWidth, FlashTokens.Notes.WindowHeight));
        SetMinimum(scale);
        AppWindow.Move(new PointInt32(placed.X, placed.Y));
        AppWindow.Resize(new SizeInt32(placed.Width, placed.Height));
    }

    // The smallest size is held in physical pixels, so a move to a monitor of another scale sets it again from the
    // tokens; the root raises Changed for its size too, which leaves the minimum alone.
    private void FollowScale()
    {
        if (_root.XamlRoot is not { } root)
        {
            return;
        }
        root.Changed -= OnXamlRootChanged;
        root.Changed += OnXamlRootChanged;
        SetMinimum(root.RasterizationScale);
    }

    private void StopFollowingScale()
    {
        if (_root.XamlRoot is { } root)
        {
            root.Changed -= OnXamlRootChanged;
        }
    }

    private void OnXamlRootChanged(XamlRoot sender, XamlRootChangedEventArgs args)
    {
        if (!_isClosing)
        {
            SetMinimum(sender.RasterizationScale);
        }
    }

    private void SetMinimum(double scale)
    {
        if (Math.Abs(scale - _minimumScale) < double.Epsilon)
        {
            return;
        }
        _minimumScale = scale;
        _presenter.PreferredMinimumWidth = (int)Math.Round(FlashTokens.Notes.WindowWidth * scale);
        _presenter.PreferredMinimumHeight = (int)Math.Round(FlashTokens.Notes.WindowHeight * scale);
    }

    // Only a restored frame is kept: a minimized or maximized window's frame is not where the user placed it.
    private void SaveFrame()
    {
        if (_presenter.State != OverlappedPresenterState.Restored)
        {
            return;
        }
        var position = AppWindow.Position;
        var size = AppWindow.Size;
        var scale = _root.XamlRoot?.RasterizationScale ?? 1;
        WindowFrameMemory.Save(_frames, FrameName, new PixelRect(position.X, position.Y, size.Width, size.Height), scale);
    }
}
