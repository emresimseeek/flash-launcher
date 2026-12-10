using Flash.Kit.PdfStudio;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

public sealed class PdfStudioTests
{
    [Fact]
    public void Zoom_StepsByTheMacFactor()
    {
        Assert.Equal(1.2, PdfZoom.In(1.0), 6);
        Assert.Equal(1.0 / 1.2, PdfZoom.Out(1.0), 6);
        Assert.Equal("120%", PdfZoom.Percent(1.2));
    }

    [Fact]
    public void Zoom_StaysInRange()
    {
        Assert.Equal(4.0, PdfZoom.In(3.9));
        Assert.Equal(0.25, PdfZoom.Out(0.26));
        Assert.Equal(1.0, PdfZoom.Clamp(double.NaN));
        Assert.Equal(1.0, PdfZoom.Clamp(-2));
        Assert.Equal("25%", PdfZoom.Percent(0.01));
    }

    [Fact]
    public void Zoom_FitShowsTheWholePage()
    {
        Assert.Equal(0.5, PdfZoom.Fit(1000, 800, 500, 600));
        Assert.Equal(2.0, PdfZoom.Fit(100, 100, 400, 200));
        Assert.Equal(4.0, PdfZoom.Fit(10, 10, 4000, 4000));
        Assert.Equal(1.0, PdfZoom.Fit(0, 100, 400, 200));
        Assert.Equal(1.0, PdfZoom.Fit(100, 100, double.NaN, 200));
    }

    [Fact]
    public void PageOrder_DeleteShowsThePageAfterTheRemovedOne()
    {
        var edit = PdfPageOrder.Delete(5, 3)!;
        Assert.Equal([1, 2, 4, 5], edit.Order);
        Assert.Equal("1-2,4-5", edit.Spec);
        Assert.Equal(3, edit.FocusPage);
        Assert.Equal(4, PdfPageOrder.Delete(5, 5)!.FocusPage);
        Assert.Equal("2-5", PdfPageOrder.Delete(5, 1)!.Spec);
        Assert.Null(PdfPageOrder.Delete(1, 1));
        Assert.Null(PdfPageOrder.Delete(5, 6));
        Assert.Null(PdfPageOrder.Delete(5, 0));
    }

    [Fact]
    public void PageOrder_DuplicateRepeatsThePage()
    {
        var dup = PdfPageOrder.Duplicate(3, 2)!;
        Assert.Equal([1, 2, 2, 3], dup.Order);
        Assert.Equal("1-2,2-3", dup.Spec);
        Assert.Equal(3, dup.FocusPage);
        Assert.Equal("1,1", PdfPageOrder.Duplicate(1, 1)!.Spec);
    }

    [Fact]
    public void PageOrder_MoveSwapsNeighbours()
    {
        var up = PdfPageOrder.Move(4, 3, -1)!;
        Assert.Equal([1, 3, 2, 4], up.Order);
        Assert.Equal("1,3,2,4", up.Spec);
        Assert.Equal(2, up.FocusPage);
        var down = PdfPageOrder.Move(4, 1, 1)!;
        Assert.Equal("2,1,3-4", down.Spec);
        Assert.Equal(2, down.FocusPage);
        Assert.Null(PdfPageOrder.Move(4, 1, -1));
        Assert.Null(PdfPageOrder.Move(4, 4, 1));
        Assert.Null(PdfPageOrder.Move(4, 2, 0));
    }

    [Fact]
    public void PageRange_ReadsSelectorsWithThePluginsRules()
    {
        Assert.Equal([1, 2, 3, 5], PdfPageRange.Check("1-3, 5", 6).Pages);
        Assert.Equal([4, 3, 2], PdfPageRange.Check("4-2", 6).Pages);
        Assert.Equal([1, 3, 5], PdfPageRange.Check("ODD", 6).Pages);
        Assert.Equal([2, 4, 6], PdfPageRange.Check(" even ", 6).Pages);
        Assert.Equal([3, 2, 1], PdfPageRange.Check("reverse", 3).Pages);
        Assert.Equal([1, 2], PdfPageRange.Check("all", 2).Pages);
        Assert.Equal([2], PdfPageRange.Check("2,,", 2).Pages);

        Assert.Equal("Page 9 is outside 1–6", PdfPageRange.Check("9", 6).Error);
        Assert.Equal("Page range \"5-7\" is outside 1–6", PdfPageRange.Check("5-7", 6).Error);
        Assert.StartsWith("Invalid page selector \"a\"", PdfPageRange.Check("1,a", 6).Error);
        Assert.False(PdfPageRange.Check("0", 6).IsValid);
        Assert.False(PdfPageRange.Check("", 6).IsValid);
        Assert.False(PdfPageRange.Check(",", 6).IsValid);
        Assert.Equal("This PDF has only 1 page (no even pages)", PdfPageRange.Check("even", 1).Error);
        Assert.False(PdfPageRange.Check("1-20000", 20000).IsValid);
        Assert.True(PdfPageRange.Check("1-3", 3).IsValid);
    }

    [Fact]
    public void PageTexts_SplitTheExtractOnItsPageMarkers()
    {
        var texts = PdfPageTexts.Parse("--- Page 1 ---\nHello world\n\n--- Page 2 ---\r\n\n--- Page 3 ---\nThird page\nline two\n");
        Assert.Equal([1, 2, 3], texts.Pages);
        Assert.Equal("Hello world", texts.Of(1));
        Assert.Equal("", texts.Of(2));
        Assert.Equal("Third page\nline two", texts.Of(3));
        Assert.Equal("", texts.Of(9));
        Assert.Equal("Hello world\n\nThird page\nline two", texts.All);
        Assert.Empty(PdfPageTexts.Parse("no markers").Pages);
    }

    [Fact]
    public void Search_CountsMatchesIgnoringCase()
    {
        var search = InvoiceSearch();
        Assert.Equal(3, search.Matches.Count);
        Assert.Equal([new PdfMatch(1), new PdfMatch(1), new PdfMatch(3)], search.Matches);
        Assert.Equal("1 of 3", search.Status);
    }

    [Fact]
    public void Search_SaysItIsReadingUntilTheTextArrives()
    {
        var search = new PdfTextSearch();
        search.Search("invoice");
        Assert.Equal("Reading text…", search.Status);
    }

    [Fact]
    public void Search_StepsThroughMatchesWithWrap()
    {
        var search = InvoiceSearch();
        Assert.Equal(1, search.Next());
        Assert.Equal(3, search.Next());
        Assert.Equal("3 of 3", search.Status);
        Assert.Equal(1, search.Next());
        Assert.Equal(3, search.Previous());
    }

    [Fact]
    public void Search_StartsFromTheShownPage()
    {
        var search = InvoiceSearch();
        search.Search("invoice", fromPage: 2);
        Assert.Equal(3, search.CurrentPage);
    }

    [Fact]
    public void Search_WithoutMatchesHasNoPage()
    {
        var search = InvoiceSearch();
        search.Search("missing");
        Assert.Equal("No matches", search.Status);
        Assert.Null(search.Next());
        Assert.Null(search.CurrentPage);
        search.Search("  ");
        Assert.Equal("", search.Status);
        Assert.Empty(search.Matches);
    }

    private static PdfTextSearch InvoiceSearch()
    {
        var search = new PdfTextSearch();
        search.Search("invoice");
        search.SetTexts(PdfPageTexts.Parse("--- Page 1 ---\nInvoice and invoice\n--- Page 2 ---\nnothing\n--- Page 3 ---\nINVOICE total"));
        return search;
    }

    [Fact]
    public void Keys_MirrorTheMacShortcutsWithControl()
    {
        static PdfStudioCommand? Doc(int key, bool shift = false, bool text = false) =>
            PdfStudioKeys.Map(new PdfStudioKey(key, IsControlDown: true, shift, IsAltDown: false, text, HasDocument: true));
        static PdfStudioCommand? Home(int key) =>
            PdfStudioKeys.Map(new PdfStudioKey(key, IsControlDown: true, IsShiftDown: false, IsAltDown: false, FieldHasText: false, HasDocument: false));

        Assert.Equal(PdfStudioCommand.Save, Doc('S'));
        Assert.Equal(PdfStudioCommand.RotateClockwise, Doc('R'));
        Assert.Equal(PdfStudioCommand.RotateCounterClockwise, Doc('R', shift: true));
        Assert.Equal(PdfStudioCommand.SplitRange, Doc('E'));
        Assert.Equal(PdfStudioCommand.ExportPng, Doc('E', shift: true));
        Assert.Equal(PdfStudioCommand.Stamp, Doc('T'));
        Assert.Equal(PdfStudioCommand.Metadata, Doc('I'));
        Assert.Equal(PdfStudioCommand.Merge, Doc('M'));
        Assert.Equal(PdfStudioCommand.DuplicatePage, Doc('D'));
        Assert.Equal(PdfStudioCommand.MovePageUp, Doc(0x26, shift: true));
        Assert.Equal(PdfStudioCommand.MovePageDown, Doc(0x28, shift: true));
        Assert.Equal(PdfStudioCommand.ToggleSidebar, Doc('B'));
        Assert.Equal(PdfStudioCommand.GoToPage, Doc('G'));
        Assert.Equal(PdfStudioCommand.CopyPageText, Doc('C', shift: true));
        Assert.Null(Doc('C'));
        Assert.Equal(PdfStudioCommand.Browse, Doc('O'));
        Assert.Equal(PdfStudioCommand.Tools, Doc('K'));
        Assert.Equal(PdfStudioCommand.ZoomFit, Doc('0'));
        Assert.Equal(PdfStudioCommand.ZoomIn, Doc(0xBB));
        Assert.Equal(PdfStudioCommand.ZoomIn, Doc(0x6B));
        Assert.Equal(PdfStudioCommand.ZoomOut, Doc(0xBD));
        Assert.Equal(PdfStudioCommand.DeletePage, Doc(0x08));
        // Ctrl+Backspace deletes a word while the field holds text.
        Assert.Null(Doc(0x08, text: true));

        Assert.Equal(PdfStudioCommand.Browse, Home('O'));
        Assert.Equal(PdfStudioCommand.Merge, Home('M'));
        Assert.Equal(PdfStudioCommand.RefreshRecents, Home('R'));
        Assert.Null(Home('S'));
        Assert.Null(Home('T'));
        Assert.Null(PdfStudioKeys.Map(new PdfStudioKey('S', IsControlDown: true, IsShiftDown: false, IsAltDown: true, FieldHasText: false, HasDocument: true)));
    }

    [Fact]
    public void Keys_PlainKeysPickRecents()
    {
        Assert.Equal(PdfStudioCommand.OpenSelected, Plain(0x0D, doc: false));
        Assert.Equal(PdfStudioCommand.RecentUp, Plain(0x26, doc: false));
        Assert.Equal(PdfStudioCommand.RecentDown, Plain(0x28, doc: false));
        Assert.Null(Plain(0x25, doc: false));
        Assert.Equal(PdfStudioCommand.Escape, Plain(0x1B, doc: false));
    }

    [Fact]
    public void Keys_PlainKeysTurnPages()
    {
        Assert.Equal(PdfStudioCommand.PreviousPage, Plain(0x25, doc: true));
        Assert.Equal(PdfStudioCommand.NextPage, Plain(0x27, doc: true));
        Assert.Null(Plain(0x27, doc: true, text: true));
        Assert.Equal(PdfStudioCommand.NextPage, Plain(0x28, doc: true));
        Assert.Null(Plain(0x0D, doc: true));
        Assert.Equal(PdfStudioCommand.NextPage, Plain(0x22, doc: true));
        Assert.Null(Plain('A', doc: true));
    }

    [Fact]
    public void Keys_PlainKeysStepThroughMatches()
    {
        Assert.Equal(PdfStudioCommand.NextMatch, Plain(0x28, doc: true, text: true));
        Assert.Equal(PdfStudioCommand.NextMatch, Plain(0x0D, doc: true, text: true));
        Assert.Equal(PdfStudioCommand.PreviousMatch, Plain(0x0D, doc: true, text: true, shift: true));
    }

    [Fact]
    public void Keys_ARepeatTakesNoDestructiveStep()
    {
        var delete = new PdfStudioKey(0x08, IsControlDown: true, IsShiftDown: false, IsAltDown: false, FieldHasText: false, HasDocument: true);
        Assert.Equal(PdfStudioCommand.DeletePage, PdfStudioKeys.Map(delete));
        Assert.Null(PdfStudioKeys.Map(delete with { IsRepeat = true }));
        Assert.Equal(PdfKeyRoute.Swallow, PdfStudioKeys.RouteUnmapped(delete with { IsRepeat = true }));
        var escape = new PdfStudioKey(0x1B, IsControlDown: false, IsShiftDown: false, IsAltDown: false, FieldHasText: false, HasDocument: true);
        Assert.Equal(PdfStudioCommand.Escape, PdfStudioKeys.Map(escape));
        Assert.Null(PdfStudioKeys.Map(escape with { IsRepeat = true }));
        Assert.Equal(PdfKeyRoute.Swallow, PdfStudioKeys.RouteUnmapped(escape with { IsRepeat = true }));
    }

    [Fact]
    public void Keys_ARepeatQueuesNoEdit()
    {
        static PdfStudioKey Held(int key, bool shift = false) =>
            new(key, IsControlDown: true, shift, IsAltDown: false, FieldHasText: false, HasDocument: true, IsRepeat: true);
        Assert.Null(PdfStudioKeys.Map(Held('D')));
        Assert.Null(PdfStudioKeys.Map(Held('R')));
        Assert.Null(PdfStudioKeys.Map(Held(0x26, shift: true)));
        Assert.Equal(PdfKeyRoute.Swallow, PdfStudioKeys.RouteUnmapped(Held('D')));
    }

    [Fact]
    public void Keys_ARepeatIsNotAConfirmingSecondPress()
    {
        var open = new PdfStudioKey('O', IsControlDown: true, IsShiftDown: false, IsAltDown: false, FieldHasText: false, HasDocument: true, IsRepeat: true);
        Assert.Null(PdfStudioKeys.Map(open));
        Assert.Null(PdfStudioKeys.Map(open with { VirtualKey = 'S' }));
        Assert.Equal(PdfKeyRoute.Swallow, PdfStudioKeys.RouteUnmapped(open));
    }

    [Fact]
    public void Keys_ARepeatStillMovesThroughTheDocument()
    {
        var next = new PdfStudioKey(0x28, IsControlDown: false, IsShiftDown: false, IsAltDown: false, FieldHasText: false, HasDocument: true, IsRepeat: true);
        Assert.Equal(PdfStudioCommand.NextPage, PdfStudioKeys.Map(next));
        Assert.Equal(PdfStudioCommand.ZoomIn, PdfStudioKeys.Map(next with { VirtualKey = 0xBB, IsControlDown = true }));
    }

    private static PdfStudioCommand? Plain(int key, bool doc, bool text = false, bool shift = false) =>
        PdfStudioKeys.Map(new PdfStudioKey(key, IsControlDown: false, shift, IsAltDown: false, text, doc));

    [Fact]
    public void Escape_StepsBackOneLayerAtATime()
    {
        Assert.Equal(PdfEscapeStep.CloseDrawer, PdfStudioKeys.EscapeStep(isDrawerOpen: true, fieldHasText: true, hasDocument: true));
        Assert.Equal(PdfEscapeStep.ClearText, PdfStudioKeys.EscapeStep(isDrawerOpen: false, fieldHasText: true, hasDocument: true));
        Assert.Equal(PdfEscapeStep.CloseDocument, PdfStudioKeys.EscapeStep(isDrawerOpen: false, fieldHasText: false, hasDocument: true));
        Assert.Equal(PdfEscapeStep.LeaveScope, PdfStudioKeys.EscapeStep(isDrawerOpen: false, fieldHasText: false, hasDocument: false));
    }

    [Fact]
    public void Menu_ListsEveryCommandWithItsShortcut()
    {
        var home = PdfStudioKeys.Menu(hasDocument: false, hasSelectedRecent: true, canEdit: true);
        Assert.Equal(
            [PdfStudioCommand.OpenSelected, PdfStudioCommand.Browse, PdfStudioCommand.Merge, PdfStudioCommand.RefreshRecents],
            home.Select(i => i.Command));
        Assert.DoesNotContain(PdfStudioKeys.Menu(hasDocument: false, hasSelectedRecent: false, canEdit: true), i => i.Command == PdfStudioCommand.OpenSelected);
        var doc = PdfStudioKeys.Menu(hasDocument: true, hasSelectedRecent: false, canEdit: true);
        Assert.All(doc, i => Assert.True(i.IsEnabled));
        Assert.Equal("Ctrl+Shift+R", doc.Single(i => i.Command == PdfStudioCommand.RotateCounterClockwise).Shortcut);
        Assert.Equal("Ctrl+Backspace", doc.Single(i => i.Command == PdfStudioCommand.DeletePage).Shortcut);
        // Every shortcut the menu names is one the key map runs.
        foreach (var item in doc.Where(i => i.Shortcut.StartsWith("Ctrl+", StringComparison.Ordinal)))
        {
            var key = item.Shortcut.Split('+')[^1] switch
            {
                "Up" => 0x26,
                "Down" => 0x28,
                "Backspace" => 0x08,
                "=" => 0xBB,
                "-" => 0xBD,
                var letter => letter[0],
            };
            var shift = item.Shortcut.Contains("Shift", StringComparison.Ordinal);
            Assert.Equal(item.Command, PdfStudioKeys.Map(new PdfStudioKey(key, IsControlDown: true, shift, IsAltDown: false, FieldHasText: false, HasDocument: true)));
        }
    }

    [Fact]
    public void Forms_BuildTheToolValuesForEachEdit()
    {
        const string work = @"C:\cache\pdf-studio\flash-studio-work.pdf";
        var rotate = PdfStudioForms.Rotate(work, 3, isClockwise: false);
        Assert.Equal("pdf-rotate", rotate.ToolId);
        Assert.Equal("270", rotate.Values["angle"]);
        Assert.Equal("3", rotate.Values["pages"]);
        Assert.Equal(work, rotate.Values["file"]);
        Assert.Equal(PdfStudioForms.OutputName, rotate.Values["filename"]);
        Assert.Equal("90", PdfStudioForms.Rotate(work, 1, isClockwise: true).Values["angle"]);

        var stamp = PdfStudioForms.Stamp(work, "DRAFT", " 1-2 ");
        Assert.Equal("pdf-stamp", stamp.ToolId);
        Assert.Equal("DRAFT", stamp.Values["text"]);
        Assert.Equal("1-2", stamp.Values["pages"]);

        var reorder = PdfStudioForms.Reorder(work, PdfPageOrder.Delete(4, 2)!, "Deleting page…");
        Assert.Equal("pdf-split", reorder.ToolId);
        Assert.Equal("range", reorder.Values["mode"]);
        Assert.Equal("1,3-4", reorder.Values["pages"]);
        Assert.Equal(PdfStudioForms.OutputName, reorder.Values["filename"]);
        Assert.Equal(PdfStudioForms.ExtractName, PdfStudioForms.Extract(work, "2").Values["filename"]);

        var merge = PdfStudioForms.Merge([@"C:\a.pdf", @"D:\b.pdf"]);
        Assert.Equal("pdf-merge", merge.ToolId);
        Assert.Equal("C:\\a.pdf\nD:\\b.pdf", merge.Values["files"]);

        var meta = PdfStudioForms.Metadata(work, new PdfMetadataEdit(" T ", "", "S", "k1, k2"));
        Assert.Equal("T", meta.Values["title"]);
        Assert.Equal("", meta.Values["author"]);
        Assert.Equal(0u, meta.SavePick);

        var text = PdfStudioForms.Text(work);
        Assert.Equal("pdf-text", text.ToolId);
        Assert.Equal(1u, text.SavePick);
        Assert.False(text.Values.ContainsKey("filename"));
    }

    [Fact]
    public void Menu_DisablesThePluginEditsForALargeFile()
    {
        var doc = PdfStudioKeys.Menu(hasDocument: true, hasSelectedRecent: false, canEdit: false);
        Assert.False(doc.Single(i => i.Command == PdfStudioCommand.RotateClockwise).IsEnabled);
        Assert.False(doc.Single(i => i.Command == PdfStudioCommand.CopyAllText).IsEnabled);
        Assert.False(doc.Single(i => i.Command == PdfStudioCommand.Merge).IsEnabled);
        Assert.True(doc.Single(i => i.Command == PdfStudioCommand.Save).IsEnabled);
        Assert.True(doc.Single(i => i.Command == PdfStudioCommand.ExportPng).IsEnabled);
        Assert.True(doc.Single(i => i.Command == PdfStudioCommand.ZoomIn).IsEnabled);
    }

    [Fact]
    public void Recents_FilterMatchesTheNameIgnoringCase()
    {
        Assert.Equal(2, PdfRecents.Filter(TwoRecents(), " ").Count);
        Assert.Equal("Invoice.pdf", PdfRecents.Filter(TwoRecents(), "INVO").Single().Name);
        Assert.Empty(PdfRecents.Filter(TwoRecents(), "zzz"));
    }

    [Fact]
    public void Recents_FilterMatchesTheFolderLabel() =>
        Assert.Equal("notes.pdf", PdfRecents.Filter(TwoRecents(), "desk").Single().Name);

    [Fact]
    public void Recents_DetailShowsTheFolderWithTheSize() =>
        Assert.Equal("Downloads \u00B7 2.0 KB", TwoRecents()[0].Detail);

    [Fact]
    public void Recents_ScanListsTheNewestOfTwoLevels()
    {
        var root = RecentsFixture();
        try
        {
            var found = PdfRecents.Scan([new PdfScanRoot("Desktop", root), new PdfScanRoot("Missing", Path.Combine(root, "none"))]);
            Assert.Equal("nested.PDF", found[0].Name);
            Assert.Equal("Desktop", found[0].FolderLabel);
            Assert.Equal("doc19.pdf", found[1].Name);
            Assert.DoesNotContain(found, f => f.Name == "deep.pdf");
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public void Recents_ScanCapsTheList()
    {
        var root = RecentsFixture();
        try
        {
            var found = PdfRecents.Scan([new PdfScanRoot("Desktop", root)]);
            Assert.Equal(PdfRecents.MaxCount, found.Count);
            Assert.DoesNotContain(found, f => f.Name == "doc00.pdf");
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public void Recents_PreviewSkipsCloudPlaceholders()
    {
        Assert.True(PdfRecents.CanPreview(FileAttributes.Normal, 1024));
        Assert.True(PdfRecents.CanPreview(FileAttributes.Archive | FileAttributes.ReadOnly, 1024));
        Assert.False(PdfRecents.CanPreview(FileAttributes.Offline, 1024));
        Assert.False(PdfRecents.CanPreview((FileAttributes)0x400000, 1024));
        Assert.False(PdfRecents.CanPreview((FileAttributes)0x40000, 1024));
    }

    [Fact]
    public void Recents_PreviewSkipsLargeFiles()
    {
        Assert.True(PdfRecents.CanPreview(FileAttributes.Normal, PdfRecents.PreviewMaxBytes));
        Assert.False(PdfRecents.CanPreview(FileAttributes.Normal, PdfRecents.PreviewMaxBytes + 1));
    }

    [Fact]
    public void Drop_NoPdfDoesNothing() => Assert.Equal(PdfDropKind.None, PdfDropPlan.For(["a.txt", ""]).Kind);

    [Fact]
    public void Drop_OnePdfOpens()
    {
        var one = PdfDropPlan.For(["a.txt", @"C:\x\one.pdf"]);
        Assert.Equal(PdfDropKind.Open, one.Kind);
        Assert.Equal([@"C:\x\one.pdf"], one.Paths);
        Assert.Single(PdfDropPlan.For([@"C:\x\a.pdf", @"c:\X\A.PDF"]).Paths);
    }

    [Fact]
    public void Drop_SeveralPdfsMerge()
    {
        var many = PdfDropPlan.For(Enumerable.Range(0, 14).Select(i => $@"C:\x\{i}.pdf").Append(@"C:\X\0.PDF"));
        Assert.Equal(PdfDropKind.Merge, many.Kind);
        Assert.Equal(PdfStudioForms.MaxMergeFiles, many.Paths.Count);
    }

    [Fact]
    public void Model_FilterKeepsTheSelectedRecent()
    {
        var model = new PdfStudioModel();
        var at = new DateTime(2026, 12, 1, 0, 0, 0, DateTimeKind.Utc);
        model.SetRecents([new(@"C:\a.pdf", "a.pdf", "Desktop", 1, at), new(@"C:\b.pdf", "b.pdf", "Downloads", 1, at)]);
        model.MoveRecentSelection(5);
        Assert.Equal("b.pdf", model.SelectedRecentFile!.Name);
        model.SetFieldText("down");
        Assert.Equal("b.pdf", model.SelectedRecentFile!.Name);
        Assert.Single(model.VisibleRecents);
    }

    [Fact]
    public void Model_AnOpenedFileStartsClean()
    {
        var model = Opened(pages: 4);
        Assert.True(model.HasDocument);
        Assert.False(model.IsDirty);
        Assert.False(model.HasMergedFiles);
        Assert.Equal("", model.FieldText);
        Assert.Equal("1 / 4", model.PageLine);
        Assert.Equal(100, model.ByteSize);
        Assert.True(model.CanEdit);
    }

    [Fact]
    public void Model_GoToStaysInTheDocument()
    {
        var model = Opened(pages: 4);
        Assert.True(model.GoTo(9));
        Assert.Equal(4, model.CurrentPage);
        Assert.False(model.GoTo(4));
        Assert.Equal(2, model.ParsePage(" 2 "));
        Assert.Null(model.ParsePage("5"));
        Assert.Null(model.ParsePage("x"));
    }

    [Fact]
    public void Model_ZoomStepsLeaveTheFit()
    {
        var model = Opened(pages: 4);
        model.Fit(600, 800, 300, 400);
        Assert.Equal(0.5, model.Zoom);
        model.ZoomIn();
        Assert.False(model.IsFitting);
        Assert.Equal(0.6, model.Zoom, 6);
        model.Fit(600, 800, 600, 800);
        Assert.Equal(0.6, model.Zoom, 6);
        model.ZoomToFit();
        model.Fit(600, 800, 600, 800);
        Assert.Equal(1.0, model.Zoom);
    }

    [Fact]
    public void Model_DrawerTogglesOpen()
    {
        var model = Opened(pages: 4);
        model.ToggleDrawer(PdfDrawer.Stamp);
        Assert.Equal(PdfDrawer.Stamp, model.Drawer);
        model.ToggleDrawer(PdfDrawer.Stamp);
        Assert.Equal(PdfDrawer.None, model.Drawer);
    }

    [Fact]
    public void Model_AnEditMarksTheDocumentDirty()
    {
        var model = Opened(pages: 4);
        model.ToggleDrawer(PdfDrawer.Split);
        var revision = model.Revision;
        model.SetDocument(new PdfOpenedDocument("ignored", null, 2, PdfPageChange.Turned(2)), 4, 120);
        Assert.True(model.IsDirty);
        Assert.Equal("b.pdf", model.DocumentName);
        Assert.Equal(@"C:\b.pdf", model.OriginalPath);
        Assert.Equal(PdfDrawer.Split, model.Drawer);
        Assert.Equal(revision + 1, model.Revision);
        Assert.Equal(2, model.CurrentPage);
        Assert.Equal(120, model.ByteSize);
    }

    [Fact]
    public void Model_SearchRunsOverTheTexts()
    {
        var model = Opened(pages: 4);
        model.SetFieldText("hello");
        Assert.Equal("Reading text…", model.Search.Status);
        model.SetTexts(PdfPageTexts.Parse("--- Page 1 ---\nhello\n--- Page 4 ---\nHello again"));
        Assert.Equal(1, model.Search.CurrentPage);
        Assert.Equal("1 of 2", model.Search.Status);
    }

    [Fact]
    public void Model_SaveClearsDirty()
    {
        var model = Opened(pages: 4);
        model.SetDocument(new PdfOpenedDocument("b.pdf", null, 1, PdfPageChange.Appended(4)), 6, 300);
        Assert.True(model.HasMergedFiles);
        model.MarkSaved(@"C:\out\final.pdf");
        Assert.False(model.IsDirty);
        Assert.False(model.HasMergedFiles);
        Assert.Equal("final.pdf", model.DocumentName);
    }

    [Fact]
    public void Model_CloseShowsTheRecentsAgain()
    {
        var model = Opened(pages: 4);
        model.CloseDocument();
        Assert.False(model.HasDocument);
        Assert.Equal(0, model.ByteSize);
        Assert.Equal(2, model.VisibleRecents.Count);
    }

    [Fact]
    public void Model_AMergedDocumentStartsDirty()
    {
        var merged = new PdfStudioModel();
        merged.SetDocument(new PdfOpenedDocument("Merged PDF", null, 1, null), 3, 10);
        Assert.True(merged.IsDirty);
        Assert.True(merged.HasMergedFiles);
    }

    [Fact]
    public void Hosting_TakesOnlyThePdfStudioVisual()
    {
        const string tools = PdfStudioHosting.PluginId;
        Assert.Equal("", PdfStudioHosting.StudioPath(tools, new Dictionary<int, PluginDocumentPage> { [0] = new("studio://open", 1, 1, "PDF Studio") }));
        Assert.Equal(@"C:\x\a.PDF", PdfStudioHosting.StudioPath(tools, new Dictionary<int, PluginDocumentPage> { [3] = new(@"C:\x\a.PDF", 1, 1, "") }));
        Assert.Null(PdfStudioHosting.StudioPath(tools, new Dictionary<int, PluginDocumentPage> { [0] = new(@"C:\x\a.docx", 1, 1, "") }));
        Assert.Null(PdfStudioHosting.StudioPath(tools, new Dictionary<int, PluginDocumentPage>()));
    }

    [Fact]
    public void Hosting_TakesTheToolsPluginThroughACommandScope() =>
        Assert.Equal("", PdfStudioHosting.StudioPath("flash/pdf-tools#studio", new Dictionary<int, PluginDocumentPage> { [0] = new("studio://open", 1, 1, "") }));

    [Fact]
    public void Hosting_LeavesAnotherPluginsPdfVisualAPreview()
    {
        var pdf = new Dictionary<int, PluginDocumentPage> { [0] = new(@"C:\x\report.pdf", 1, 1, "Report") };
        Assert.Null(PdfStudioHosting.StudioPath("acme/files", pdf));
        Assert.Null(PdfStudioHosting.StudioPath("acme/files", new Dictionary<int, PluginDocumentPage> { [0] = new("studio://open", 1, 1, "") }));
        Assert.Null(PdfStudioHosting.StudioPath("flash/pdf-tools-extra", pdf));
        Assert.False(PdfStudioHosting.IsStudioPlugin("acme/pdf-tools"));
    }

    [Fact]
    public void Route_KeepsHiddenRowsUnreachable()
    {
        Assert.Equal(PdfKeyRoute.Swallow, Route(0x0D));
        Assert.Equal(PdfKeyRoute.Swallow, Route(0x09));
        Assert.Equal(PdfKeyRoute.Swallow, Route(0x26, doc: false, text: true));
        Assert.Equal(PdfKeyRoute.Swallow, Route('Q', control: true));
        Assert.Equal(PdfKeyRoute.Swallow, Route(0x08));
        Assert.Equal(PdfKeyRoute.Launcher, Route(0x08, doc: false));
        Assert.Equal(PdfKeyRoute.Launcher, Route(0xBC, control: true));
    }

    [Fact]
    public void Route_KeepsTheFieldEditable()
    {
        Assert.Equal(PdfKeyRoute.Field, Route(0x08, text: true));
        Assert.Equal(PdfKeyRoute.Field, Route(0x08, control: true, text: true));
        foreach (var edit in new[] { 'A', 'C', 'V', 'X', 'Z', 'Y' })
        {
            Assert.Equal(PdfKeyRoute.Field, Route(edit, control: true, text: true));
        }
        Assert.Equal(PdfKeyRoute.Field, Route('A'));
        Assert.Equal(PdfKeyRoute.Field, Route(0x25, text: true));
    }

    private static PdfKeyRoute Route(int key, bool control = false, bool text = false, bool doc = true) =>
        PdfStudioKeys.RouteUnmapped(new PdfStudioKey(key, control, IsShiftDown: false, IsAltDown: false, text, doc));

    private static IReadOnlyList<PdfRecentFile> TwoRecents()
    {
        var at = new DateTime(2026, 12, 1, 0, 0, 0, DateTimeKind.Utc);
        return
        [
            new(@"C:\u\Downloads\Invoice.pdf", "Invoice.pdf", "Downloads", 2048, at),
            new(@"C:\u\Desktop\notes.pdf", "notes.pdf", "Desktop", 10, at),
        ];
    }

    // Twenty PDFs at the top, a newer one a level down and the newest two levels down, where the scan stops.
    private static string RecentsFixture()
    {
        var root = Path.Combine(Path.GetTempPath(), "flash-pdf-recents-" + Guid.NewGuid().ToString("N"));
        var deep = Directory.CreateDirectory(Path.Combine(root, "a", "b")).FullName;
        var start = new DateTime(2026, 1, 1, 0, 0, 0, DateTimeKind.Utc);
        for (var i = 0; i < 20; i++)
        {
            var file = Path.Combine(root, $"doc{i:00}.pdf");
            File.WriteAllText(file, "x");
            File.SetLastWriteTimeUtc(file, start.AddDays(i));
        }
        var nested = Path.Combine(root, "a", "nested.PDF");
        File.WriteAllText(nested, "x");
        File.SetLastWriteTimeUtc(nested, start.AddDays(100));
        var tooDeep = Path.Combine(deep, "deep.pdf");
        File.WriteAllText(tooDeep, "x");
        File.SetLastWriteTimeUtc(tooDeep, start.AddDays(200));
        File.WriteAllText(Path.Combine(root, "skip.txt"), "x");
        return root;
    }

    private static PdfStudioModel Opened(int pages)
    {
        var model = new PdfStudioModel();
        var at = new DateTime(2026, 12, 1, 0, 0, 0, DateTimeKind.Utc);
        model.SetRecents([new(@"C:\a.pdf", "a.pdf", "Desktop", 1, at), new(@"C:\b.pdf", "b.pdf", "Downloads", 1, at)]);
        model.SetDocument(new PdfOpenedDocument("b.pdf", @"C:\b.pdf", 1, null), pages, 100);
        return model;
    }
}
