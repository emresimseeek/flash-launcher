using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.PdfStudio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Flash.App.Launcher;

internal sealed partial class PdfStudioView
{
    private readonly TextBox _splitPages = SettingsUi.Field("", "Pages such as 1-3, 5, odd, even", "flash.pdfstudio.split");
    private readonly TextBlock _splitCheck = SettingsUi.Text("", "SettingsNote");
    private readonly TextBox _stampText = SettingsUi.Field("CONFIDENTIAL", "Stamp text", "flash.pdfstudio.stamp");
    private readonly TextBox _stampPages = SettingsUi.Field("", "Pages (blank stamps every page)");
    private readonly TextBox _metaTitle = SettingsUi.Field("", "Title (blank keeps it)", "flash.pdfstudio.title");
    private readonly TextBox _metaAuthor = SettingsUi.Field("", "Author (blank keeps it)");
    private readonly TextBox _metaSubject = SettingsUi.Field("", "Subject (blank keeps it)");
    private readonly TextBox _metaKeywords = SettingsUi.Field("", "Keywords (blank keeps them)");
    private readonly TextBox _goToPage = SettingsUi.Field("", "Page number", "flash.pdfstudio.goto");
    private PdfDrawer _drawnDrawer = PdfDrawer.None;

    /// <summary>Runs <paramref name="command"/>; false when it does not apply now.</summary>
    public bool Run(PdfStudioCommand command)
    {
        // Opening the tools menu is how a warned command is picked again, so it keeps the warning.
        if (command != PdfStudioCommand.Tools)
        {
            _guard.Disarm(command);
        }
        if (RunAnywhere(command) is { } done)
        {
            return done;
        }
        if (!_model.HasDocument)
        {
            return false;
        }
        if (PdfStudioLimits.NeedsPlugin(command) && !_model.CanEdit)
        {
            ShowLine(PdfStudioLimits.TooLargeLine, isError: false);
            return true;
        }
        return RunEdit(command) || RunView(command);
    }

    // The commands that work with or without a document; null for the others.
    private bool? RunAnywhere(PdfStudioCommand command)
    {
        switch (command)
        {
            case PdfStudioCommand.OpenSelected when !_model.HasDocument && _model.SelectedRecentFile is { } recent:
                _ = OpenAsync(recent.Path);
                return true;
            case PdfStudioCommand.Browse:
                if (_guard.Confirm(PdfStudioCommand.Browse, _model.IsDirty))
                {
                    _ = BrowseAsync();
                }
                else
                {
                    ShowLine($"{_model.DocumentName} has unsaved edits: Ctrl+S saves them, Ctrl+O again opens another PDF", isError: false);
                }
                return true;
            case PdfStudioCommand.Merge:
                _ = PickMergeAsync();
                return true;
            case PdfStudioCommand.RefreshRecents when !_model.HasDocument:
                ScanRecents();
                return true;
            case PdfStudioCommand.RecentUp or PdfStudioCommand.RecentDown when !_model.HasDocument:
                _model.MoveRecentSelection(command == PdfStudioCommand.RecentUp ? -1 : 1);
                SyncRecentSelection();
                return true;
            case PdfStudioCommand.Tools:
                ShowTools();
                return true;
            case PdfStudioCommand.Escape:
                return false;
            default:
                return null;
        }
    }

    // The commands that change the document through the plugin, or open a drawer for one.
    private bool RunEdit(PdfStudioCommand command)
    {
        switch (command)
        {
            case PdfStudioCommand.RotateClockwise or PdfStudioCommand.RotateCounterClockwise:
                Rotate(command == PdfStudioCommand.RotateClockwise);
                return true;
            case PdfStudioCommand.SplitRange:
                OpenDrawer(PdfDrawer.Split);
                return true;
            case PdfStudioCommand.Stamp:
                OpenDrawer(PdfDrawer.Stamp);
                return true;
            case PdfStudioCommand.Metadata:
                OpenDrawer(PdfDrawer.Metadata);
                return true;
            case PdfStudioCommand.DuplicatePage:
                Reorder(PdfPageOrder.Duplicate, "Duplicating page…");
                return true;
            case PdfStudioCommand.MovePageUp or PdfStudioCommand.MovePageDown:
                var by = command == PdfStudioCommand.MovePageUp ? -1 : 1;
                Reorder((count, page) => PdfPageOrder.Move(count, page, by), "Moving page…");
                return true;
            case PdfStudioCommand.DeletePage:
                Reorder(PdfPageOrder.Delete, "Removing page…");
                return true;
            case PdfStudioCommand.CopyPageText:
                CopyPageText();
                return true;
            case PdfStudioCommand.CopyAllText:
                CopyAllText();
                return true;
            default:
                return false;
        }
    }

    // The commands that only look at the document, save it or close it.
    private bool RunView(PdfStudioCommand command)
    {
        switch (command)
        {
            case PdfStudioCommand.Save:
                _ = SaveAsync();
                return true;
            case PdfStudioCommand.GoToPage:
                OpenDrawer(PdfDrawer.GoToPage);
                return true;
            case PdfStudioCommand.ToggleSidebar:
                _model.ToggleSidebar();
                Refresh();
                return true;
            case PdfStudioCommand.ExportPng:
                _ = ExportPngAsync();
                return true;
            case PdfStudioCommand.RevealOriginal or PdfStudioCommand.OpenInDefaultApp:
                ShowOriginal(command == PdfStudioCommand.RevealOriginal);
                return true;
            case PdfStudioCommand.CloseDocument:
                CloseWithConfirm("Close PDF");
                return true;
            case PdfStudioCommand.ZoomIn or PdfStudioCommand.ZoomOut or PdfStudioCommand.ZoomFit:
                Zoom(command);
                return true;
            case PdfStudioCommand.PreviousPage or PdfStudioCommand.NextPage:
                GoTo(_model.CurrentPage + (command == PdfStudioCommand.PreviousPage ? -1 : 1));
                return true;
            case PdfStudioCommand.PreviousMatch or PdfStudioCommand.NextMatch:
                if ((command == PdfStudioCommand.NextMatch ? _model.Search.Next() : _model.Search.Previous()) is { } match)
                {
                    GoTo(match);
                }
                Refresh();
                return true;
            default:
                return false;
        }
    }

    private void Zoom(PdfStudioCommand command)
    {
        switch (command)
        {
            case PdfStudioCommand.ZoomIn:
                _model.ZoomIn();
                break;
            case PdfStudioCommand.ZoomOut:
                _model.ZoomOut();
                break;
            default:
                _model.ZoomToFit();
                break;
        }
        ApplyZoom(isSettling: true);
    }

    // The original file opens or shows as it is on disk; unsaved edits stay in the studio meanwhile.
    private void ShowOriginal(bool isReveal)
    {
        if (_model.OriginalPath is not { } original)
        {
            ShowLine("Save the merged PDF first", isError: false);
            return;
        }
        if (isReveal)
        {
            _services.Files.Reveal(original);
            return;
        }
        if (_model.IsDirty)
        {
            ShowLine($"Opened the saved {_model.DocumentName}; the unsaved edits stay here", isError: false);
        }
        _services.Files.OpenFile(original);
    }

    private void ShowTools()
    {
        var menu = new MenuFlyout();
        if (_model.HasDocument && !_model.CanEdit)
        {
            menu.Items.Add(new MenuFlyoutItem { Text = PdfStudioLimits.TooLargeLine, IsEnabled = false, KeyboardAcceleratorTextOverride = " " });
            menu.Items.Add(new MenuFlyoutSeparator());
        }
        foreach (var item in PdfStudioKeys.Menu(_model.HasDocument, _model.SelectedRecentFile is not null, _model.CanEdit))
        {
            var entry = new MenuFlyoutItem
            {
                Text = item.Title,
                IsEnabled = item.IsEnabled,
                KeyboardAcceleratorTextOverride = item.Shortcut.Length > 0 ? item.Shortcut : " ",
            };
            var command = item.Command;
            entry.Click += (_, _) => Run(command);
            menu.Items.Add(entry);
        }
        // The flyout takes the focus while open; the field gets it back so the studio's keys work again.
        menu.Closed += (_, _) => FocusField?.Invoke();
        menu.ShowAt(_tools);
    }

    private void OpenDrawer(PdfDrawer drawer)
    {
        _model.ToggleDrawer(drawer);
        Refresh();
        if (_model.Drawer == PdfDrawer.None)
        {
            FocusField?.Invoke();
            return;
        }
        var first = drawer switch
        {
            PdfDrawer.Split => _splitPages,
            PdfDrawer.Stamp => _stampText,
            PdfDrawer.Metadata => _metaTitle,
            _ => _goToPage,
        };
        if (drawer == PdfDrawer.GoToPage)
        {
            _goToPage.Text = "";
        }
        _ = first.Focus(FocusState.Programmatic);
        first.SelectAll();
    }

    private void RefreshDrawer()
    {
        _drawer.Visibility = _model.Drawer == PdfDrawer.None ? Visibility.Collapsed : Visibility.Visible;
        if (_model.Drawer == _drawnDrawer)
        {
            return;
        }
        _drawnDrawer = _model.Drawer;
        _drawer.Child = _model.Drawer switch
        {
            PdfDrawer.Split => DrawerCard(
                "Split / Extract Pages",
                [_splitPages, _splitCheck],
                SettingsUi.Button("Extract & Save…", SubmitSplit, primary: true)),
            PdfDrawer.Stamp => DrawerCard(
                "Stamp / Watermark",
                [_stampText, _stampPages],
                SettingsUi.Button("Stamp", SubmitStamp, primary: true)),
            PdfDrawer.Metadata => DrawerCard(
                "PDF Metadata",
                [_metaTitle, _metaAuthor, _metaSubject, _metaKeywords],
                SettingsUi.Button("Apply", SubmitMetadata, primary: true)),
            PdfDrawer.GoToPage => DrawerCard(
                "Go to Page",
                [_goToPage],
                SettingsUi.Button("Go", SubmitGoTo, primary: true)),
            _ => null,
        };
    }

    private static Border DrawerCard(string title, UIElement[] fields, Button submit)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Form.FieldGap };
        row.Children.Add(SettingsUi.Text(title, "SettingsBodyMedium"));
        foreach (var field in fields)
        {
            if (field is FrameworkElement element)
            {
                element.VerticalAlignment = VerticalAlignment.Center;
            }
            row.Children.Add(field);
        }
        row.Children.Add(submit);
        return SettingsUi.Card(new ScrollViewer
        {
            Content = row,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            IsTabStop = false,
        });
    }

    // Enter in a drawer field submits it and Esc closes it, as in the Mac studio's drawers.
    private void WireDrawerKeys()
    {
        foreach (var (field, submit) in new (TextBox, Action)[]
        {
            (_splitPages, SubmitSplit), (_stampText, SubmitStamp), (_stampPages, SubmitStamp),
            (_metaTitle, SubmitMetadata), (_metaAuthor, SubmitMetadata), (_metaSubject, SubmitMetadata), (_metaKeywords, SubmitMetadata),
            (_goToPage, SubmitGoTo),
        })
        {
            field.PreviewKeyDown += (_, e) =>
            {
                if (e.Key == VirtualKey.Enter)
                {
                    e.Handled = true;
                    submit();
                }
                else if (e.Key == VirtualKey.Escape)
                {
                    e.Handled = true;
                    _model.CloseDrawer();
                    Refresh();
                    FocusField?.Invoke();
                }
            };
        }
        _splitPages.TextChanged += (_, _) =>
        {
            var check = PdfPageRange.Check(_splitPages.Text, _model.PageCount);
            _splitCheck.Text = _splitPages.Text.Trim().Length == 0 ? ""
                : check.Error ?? $"{check.Pages.Count} page(s)";
            _splitCheck.Style = SettingsUi.StyleOf(check.IsValid || _splitPages.Text.Trim().Length == 0 ? "SettingsNote" : "SettingsError");
        };
    }

    private void CloseDrawerAfterSubmit()
    {
        _model.CloseDrawer();
        Refresh();
        FocusField?.Invoke();
    }

    private void SubmitSplit()
    {
        var check = PdfPageRange.Check(_splitPages.Text, _model.PageCount);
        if (!check.IsValid)
        {
            ShowLine(check.Error, isError: true);
            return;
        }
        var spec = _splitPages.Text.Trim();
        CloseDrawerAfterSubmit();
        _edits.Enqueue(new PdfEdit(
            "Extracting pages…",
            () => _model.CanEdit ? PdfStudioForms.Extract(WorkPath, spec) : null,
            (outcome, _) => SaveExtractAsync(outcome)));
        Refresh();
    }

    private void SubmitStamp()
    {
        var text = _stampText.Text.Trim();
        if (text.Length == 0)
        {
            ShowLine("Enter the stamp text", isError: true);
            return;
        }
        var pages = _stampPages.Text.Trim();
        if (pages.Length > 0 && PdfPageRange.Check(pages, _model.PageCount) is { IsValid: false } check)
        {
            ShowLine(check.Error, isError: true);
            return;
        }
        CloseDrawerAfterSubmit();
        Edit("Stamping…", () => (PdfStudioForms.Stamp(WorkPath, text, pages), PdfPageChange.Stamped(pages, _model.PageCount), _model.CurrentPage));
    }

    private void SubmitMetadata()
    {
        var metadata = new PdfMetadataEdit(_metaTitle.Text, _metaAuthor.Text, _metaSubject.Text, _metaKeywords.Text);
        if ((metadata.Title + metadata.Author + metadata.Subject + metadata.Keywords).Trim().Length == 0)
        {
            ShowLine("Fill at least one field; blank fields keep their value", isError: true);
            return;
        }
        CloseDrawerAfterSubmit();
        Edit("Updating metadata…", () => (PdfStudioForms.Metadata(WorkPath, metadata), PdfPageChange.None, _model.CurrentPage));
    }

    private void SubmitGoTo()
    {
        if (_model.ParsePage(_goToPage.Text) is not { } page)
        {
            ShowLine($"Enter a page from 1 to {_model.PageCount}", isError: true);
            return;
        }
        CloseDrawerAfterSubmit();
        GoTo(page);
    }
}
