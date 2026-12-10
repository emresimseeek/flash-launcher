using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Notes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App.Notes;

/// <summary>The notes tab: the searchable sidebar, the title bar and the Markdown editor or its preview.</summary>
internal sealed partial class NotesWindow
{
    private readonly Grid _notesSplit = new();
    private readonly Grid _sidebar = new();
    private readonly TextBox _search = NotesLook.Field("flash.notes.search", "Search notes… (Ctrl+F)", NotesLook.SearchHeight);
    private readonly StackPanel _noteRows = new() { Spacing = FlashTokens.Space.Xs };
    private readonly ScrollViewer _noteScroller = new();
    private readonly StackPanel _sidebarEmpty = new() { Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
    private readonly Grid _editorPane = new();
    private readonly StackPanel _noNoteState = new() { Spacing = FlashTokens.Space.M, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
    private readonly Grid _noteView = new();
    private readonly TextBox _title = new();
    private readonly Button _pinNoteButton = NotesLook.Pill("flash.notes.pin-note", "Pin Note (Ctrl+Shift+P)", () => { });
    private readonly TextBox _editor = new();
    private readonly ScrollViewer _preview = new();
    private readonly StackPanel _previewBlocks = new() { Spacing = FlashTokens.Space.S, MaxWidth = NotesLook.EditorMaxWidth, HorizontalAlignment = HorizontalAlignment.Left };
    private readonly Border _sidebarLine = NotesLook.Hairline(isVertical: true);
    private string _noteRowsKey = "";
    private bool _isSyncingText;

    private void BuildNotesParts()
    {
        BuildSidebar();
        BuildEditorPane();
        _notesSplit.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _notesSplit.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _notesSplit.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(_sidebarLine, 1);
        Grid.SetColumn(_editorPane, 2);
        _notesSplit.Children.Add(_sidebar);
        _notesSplit.Children.Add(_sidebarLine);
        _notesSplit.Children.Add(_editorPane);
    }

    private void BuildSidebar()
    {
        _sidebar.Width = FlashTokens.Notes.SidebarWidth;
        _sidebar.Background = NotesLook.Brush("FlashBgSidebarBrush");
        _sidebar.RowSpacing = FlashTokens.Space.S;
        _sidebar.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _sidebar.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var searchRow = new Grid { ColumnSpacing = FlashTokens.Space.S, Margin = new Thickness(FlashTokens.Space.S, FlashTokens.Space.S, FlashTokens.Space.S, 0) };
        searchRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        searchRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(_search, 1);
        searchRow.Children.Add(NotesLook.Glyph(Symbol.Find, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        searchRow.Children.Add(_search);
        _search.TextChanged += (_, _) =>
        {
            if (!_isSyncingText)
            {
                _model.SetSearchQuery(_search.Text);
            }
        };
        _search.PreviewKeyDown += OnSearchKey;
        _noteRows.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.S);
        _noteScroller.Content = _noteRows;
        _noteScroller.VerticalScrollBarVisibility = ScrollBarVisibility.Hidden;
        _sidebarEmpty.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0);
        Grid.SetRow(_noteScroller, 1);
        Grid.SetRow(_sidebarEmpty, 1);
        _sidebar.Children.Add(searchRow);
        _sidebar.Children.Add(_noteScroller);
        _sidebar.Children.Add(_sidebarEmpty);
    }

    // The search field's own keys: Enter opens the first hit, the arrows step through the notes.
    private void OnSearchKey(object sender, KeyRoutedEventArgs e)
    {
        if (_isComposing)
        {
            return;
        }
        switch (e.Key)
        {
            case VirtualKey.Enter when _model.FilteredNotes.Count > 0:
                _model.SelectNote(_model.FilteredNotes[0].Id);
                FocusField(NotesFocus.Editor);
                e.Handled = true;
                break;
            case VirtualKey.Down or VirtualKey.Up:
                _ = _model.SelectAdjacentNote(e.Key == VirtualKey.Down ? 1 : -1);
                e.Handled = true;
                break;
            default:
                break;
        }
    }

    private void BuildEditorPane()
    {
        _editorPane.Background = NotesLook.Brush("FlashBgWindowBrush");
        _noNoteState.Children.Add(Centered(NotesLook.Line("Press Ctrl+N to start a new Markdown note", "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
        _noNoteState.Children.Add(NewNoteButton("flash.notes.empty-new"));
        _noteView.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _noteView.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _noteView.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var line = NotesLook.Hairline(isVertical: false);
        Grid.SetRow(line, 1);
        Grid.SetRow(_editor, 2);
        Grid.SetRow(_preview, 2);
        _noteView.Children.Add(BuildTitleBar());
        _noteView.Children.Add(line);
        _noteView.Children.Add(BuildEditor());
        _noteView.Children.Add(BuildPreview());
        _editorPane.Children.Add(_noNoteState);
        _editorPane.Children.Add(_noteView);
    }

    private Grid BuildTitleBar()
    {
        var bar = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Notes.EditorPadding, FlashTokens.Space.M, FlashTokens.Notes.EditorPadding, FlashTokens.Space.M),
        };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _title.Style = SettingsUi.StyleOf("SettingsTextBox");
        _title.PlaceholderText = "Note title";
        _title.FontSize = FlashTokens.Font.Size.Heading1;
        _title.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Medium);
        _title.Background = NotesLook.Brush("FlashBgWindowBrush");
        _title.BorderThickness = new Thickness(0);
        AutomationProperties.SetAutomationId(_title, "flash.notes.title");
        AutomationProperties.SetName(_title, "Note title");
        _title.TextChanged += (_, _) =>
        {
            if (!_isSyncingText)
            {
                _model.UpdateDraftTitle(_title.Text);
            }
        };
        _title.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter && !_isComposing)
            {
                FocusField(NotesFocus.Editor);
                e.Handled = true;
            }
        };
        _pinNoteButton.Click += (_, _) => _model.TogglePinSelectedNote();
        Grid.SetColumn(_pinNoteButton, 1);
        bar.Children.Add(_title);
        bar.Children.Add(_pinNoteButton);
        return bar;
    }

    private TextBox BuildEditor()
    {
        _editor.Style = SettingsUi.StyleOf("SettingsTextBox");
        _editor.AcceptsReturn = true;
        _editor.TextWrapping = TextWrapping.Wrap;
        _editor.IsSpellCheckEnabled = false;
        _editor.FontSize = FlashTokens.Font.Size.Body;
        _editor.Background = NotesLook.Brush("FlashBgWindowBrush");
        _editor.BorderThickness = new Thickness(0);
        _editor.Margin = new Thickness(FlashTokens.Notes.EditorPadding, FlashTokens.Space.M, FlashTokens.Notes.EditorPadding, FlashTokens.Space.M);
        _editor.VerticalAlignment = VerticalAlignment.Stretch;
        ScrollViewer.SetVerticalScrollBarVisibility(_editor, ScrollBarVisibility.Auto);
        AutomationProperties.SetAutomationId(_editor, "flash.notes.editor");
        AutomationProperties.SetName(_editor, "Markdown");
        _editor.TextChanged += (_, _) =>
        {
            if (!_isSyncingText)
            {
                _model.UpdateDraftBody(_editor.Text);
            }
        };
        return _editor;
    }

    private ScrollViewer BuildPreview()
    {
        _previewBlocks.Margin = new Thickness(FlashTokens.Notes.EditorPadding);
        _preview.Content = _previewBlocks;
        AutomationProperties.SetAutomationId(_preview, "flash.notes.preview");
        return _preview;
    }

    private Grid RenderNotes()
    {
        var hasSidebar = _model.IsSidebarVisible;
        _sidebar.Visibility = _sidebarLine.Visibility = hasSidebar ? Visibility.Visible : Visibility.Collapsed;
        Sync(_search, _model.SearchQuery);
        RenderNoteRows();
        var note = _model.SelectedNoteId is not null;
        _noNoteState.Visibility = note ? Visibility.Collapsed : Visibility.Visible;
        _noteView.Visibility = note ? Visibility.Visible : Visibility.Collapsed;
        if (note)
        {
            Sync(_title, _model.DraftTitle);
            Sync(_editor, _model.DraftBody);
            var pinned = _model.IsDraftPinned;
            _pinNoteButton.Content = NotesLook.Glyph(pinned ? Symbol.Pin : Symbol.UnPin, FlashTokens.Font.Size.Footer, pinned ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush");
            NotesLook.Paint(_pinNoteButton, isActive: false, "FlashBgWindowBrush");
            var tip = pinned ? "Unpin Note (Ctrl+Shift+P)" : "Pin Note (Ctrl+Shift+P)";
            ToolTipService.SetToolTip(_pinNoteButton, tip);
            AutomationProperties.SetName(_pinNoteButton, tip);
            var isPreview = _model.EditorMode == NoteEditorMode.Preview;
            _editor.Visibility = isPreview ? Visibility.Collapsed : Visibility.Visible;
            _preview.Visibility = isPreview ? Visibility.Visible : Visibility.Collapsed;
            if (isPreview)
            {
                RenderPreview();
            }
        }
        return _notesSplit;
    }

    // Writing the text back only when it really differs keeps the caret where the user left it; a write that
    // must happen still keeps the selection inside the new text.
    private void Sync(TextBox box, string text, bool isTrimmedOnSave = true)
    {
        if (!NotesText.NeedsRewrite(box.Text, text, isTrimmedOnSave && box.FocusState != FocusState.Unfocused))
        {
            return;
        }
        var (start, length) = (box.SelectionStart, box.SelectionLength);
        _isSyncingText = true;
        box.Text = text;
        (box.SelectionStart, box.SelectionLength) = NotesText.KeptSelection(start, length, box.Text.Length);
        _isSyncingText = false;
    }

    // Typing in the editor re-renders the window for the footer; the rows are rebuilt only when they change.
    private void RenderNoteRows()
    {
        var notes = _model.FilteredNotes;
        var key = string.Join('\n', notes.Select(n => $"{n.Id}\t{n.Title}\t{n.IsPinned}\t{NotesText.FirstLine(n.Body)}"))
            + $"\u0001{_model.SelectedNoteId}\u0001{_model.Notes.Count}";
        if (key == _noteRowsKey)
        {
            return;
        }
        _noteRowsKey = key;
        _noteRows.Children.Clear();
        foreach (var note in notes)
        {
            _noteRows.Children.Add(NoteRow(note));
        }
        var isEmpty = notes.Count == 0;
        _noteScroller.Visibility = isEmpty ? Visibility.Collapsed : Visibility.Visible;
        _sidebarEmpty.Visibility = isEmpty ? Visibility.Visible : Visibility.Collapsed;
        _sidebarEmpty.Children.Clear();
        if (isEmpty)
        {
            var hasNone = _model.Notes.Count == 0;
            _sidebarEmpty.Children.Add(Centered(NotesLook.Line(hasNone ? "No notes yet" : "No matching notes", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush")));
            if (hasNone)
            {
                _sidebarEmpty.Children.Add(NewNoteButton("flash.notes.sidebar-new"));
            }
        }
    }

    private Grid NoteRow(FlashNoteItem note)
    {
        var isSelected = _model.SelectedNoteId == note.Id;
        var rest = isSelected ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush";
        var row = new Grid
        {
            ColumnSpacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.S),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Background = NotesLook.Brush(rest),
            BorderBrush = NotesLook.Brush(isSelected ? "FlashStrokeControlBrush" : rest),
        };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        if (note.IsPinned)
        {
            head.Children.Add(NotesLook.Glyph(Symbol.Pin, FlashTokens.Font.Size.Keycap, "FlashAccentTextBrush"));
        }
        head.Children.Add(NotesLook.Line(note.Title.Length == 0 ? NotesText.UntitledNote : note.Title,
            isSelected ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer));
        var text = new StackPanel { Spacing = FlashTokens.Space.Xs };
        text.Children.Add(head);
        text.Children.Add(NotesLook.Line(NotesText.FirstLine(note.Body) ?? "No additional text", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        var trash = NotesLook.Pill($"flash.notes.row-delete.{note.Id}", "Delete Note (Ctrl+Del)", () => _model.DeleteNote(note.Id));
        trash.Content = NotesLook.Glyph(Symbol.Delete, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        trash.Visibility = Visibility.Collapsed;
        Grid.SetColumn(trash, 1);
        row.Children.Add(text);
        row.Children.Add(trash);
        row.Tapped += (_, _) =>
        {
            // The row trash deletes the note first; a tap that reaches the row then has nothing to select.
            if (!_model.Notes.Any(n => n.Id == note.Id))
            {
                return;
            }
            _model.SelectNote(note.Id);
            FocusField(NotesFocus.Editor);
        };
        row.PointerEntered += (_, _) =>
        {
            trash.Visibility = Visibility.Visible;
            row.Background = NotesLook.Brush(isSelected ? "FlashFillSelectedBrush" : "FlashFillHoverBrush");
            NotesLook.Paint(trash, isActive: false, isSelected ? "FlashFillSelectedBrush" : "FlashFillHoverBrush");
        };
        row.PointerExited += (_, _) =>
        {
            trash.Visibility = Visibility.Collapsed;
            row.Background = NotesLook.Brush(rest);
        };
        row.ContextFlyout = NoteMenu(note);
        AutomationProperties.SetAutomationId(row, $"flash.notes.row.{note.Id}");
        AutomationProperties.SetName(row, note.Title.Length == 0 ? NotesText.UntitledNote : note.Title);
        return row;
    }

    private MenuFlyout NoteMenu(FlashNoteItem note)
    {
        var pin = new MenuFlyoutItem { Text = note.IsPinned ? "Unpin Note" : "Pin Note" };
        pin.Click += (_, _) =>
        {
            _model.SelectNote(note.Id);
            _model.TogglePinSelectedNote();
        };
        var delete = new MenuFlyoutItem { Text = "Delete Note" };
        delete.Click += (_, _) => _model.DeleteNote(note.Id);
        var menu = new MenuFlyout();
        menu.Items.Add(pin);
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(delete);
        return menu;
    }

    private Button NewNoteButton(string automationId)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsPrimaryButton"),
            Content = "New Note  Ctrl+N",
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(button, automationId);
        button.Click += (_, _) => FocusField(NotesKeys.New(_model));
        return button;
    }

    private static TextBlock Centered(TextBlock text)
    {
        text.HorizontalAlignment = HorizontalAlignment.Center;
        text.TextAlignment = TextAlignment.Center;
        return text;
    }

    private void RenderPreview()
    {
        _previewBlocks.Children.Clear();
        var blocks = _model.PreviewBlocks;
        if (blocks.Count == 0)
        {
            _previewBlocks.Children.Add(NotesLook.Line("Empty note — press Ctrl+P to edit", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            return;
        }
        foreach (var block in blocks)
        {
            _previewBlocks.Children.Add(PreviewBlock(block));
        }
    }

    private static FrameworkElement PreviewBlock(MarkdownBlock block) => block.Kind switch
    {
        MarkdownBlockKind.Heading1 => Styled(block.Text, "SettingsPageTitle", FlashTokens.Font.Size.Heading1, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading2 => Styled(block.Text, "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Heading3 => Styled(block.Text, "SettingsSubheading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"),
        MarkdownBlockKind.Bullet => Beside(Wrapped("•", "SettingsBody", FlashTokens.Font.Size.Body, "FlashAccentTextBrush"),
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush")),
        MarkdownBlockKind.Quote => Beside(new Border { Width = FlashTokens.Page.QuoteBarWidth, Background = NotesLook.Brush("FlashAccentFillBrush") },
            Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")),
        MarkdownBlockKind.Code => CodeBlock(block.Text),
        _ => Styled(block.Text, "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"),
    };

    private static TextBlock Wrapped(string text, string style, double size, string brush)
    {
        var line = NotesLook.Line(text, style, size, brush);
        line.TextWrapping = TextWrapping.Wrap;
        line.TextTrimming = TextTrimming.None;
        line.IsTextSelectionEnabled = true;
        line.VerticalAlignment = VerticalAlignment.Top;
        return line;
    }

    // Every block but code draws its inline Markdown, as the Mac preview's text does.
    private static TextBlock Styled(string text, string style, double size, string brush)
    {
        var line = Wrapped("", style, size, brush);
        foreach (var span in InlineMarkdown.Parse(text))
        {
            var run = new Run { Text = span.Text };
            if (span.Style.HasFlag(InlineStyle.Bold))
            {
                run.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Bold);
            }
            if (span.Style.HasFlag(InlineStyle.Italic))
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            if (span.Style.HasFlag(InlineStyle.Code))
            {
                run.FontFamily = NotesLook.Mono;
                run.FontSize = FlashTokens.Font.Size.Code;
            }
            if (span.Style.HasFlag(InlineStyle.Strikethrough))
            {
                run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            }
            if (span.Link is not { } address)
            {
                line.Inlines.Add(run);
                continue;
            }
            // The parser only links web and mail addresses, so a click hands the system nothing it would run.
            var link = new Hyperlink { NavigateUri = address, Foreground = NotesLook.Brush("FlashAccentTextBrush") };
            link.Inlines.Add(run);
            line.Inlines.Add(link);
        }
        return line;
    }

    private static Grid Beside(FrameworkElement lead, FrameworkElement text)
    {
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(text, 1);
        grid.Children.Add(lead);
        grid.Children.Add(text);
        return grid;
    }

    private static Border CodeBlock(string text)
    {
        var code = Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
        code.FontFamily = NotesLook.Mono;
        return new Border
        {
            Background = NotesLook.Brush("FlashBgCardBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.S),
            Child = code,
        };
    }
}
