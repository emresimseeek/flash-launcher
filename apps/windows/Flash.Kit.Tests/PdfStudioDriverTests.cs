using Flash.Core;
using Flash.Kit.PdfStudio;

namespace Flash.Kit.Tests;

public sealed class PdfStudioDriverTests
{
    private const string Plugin = "flash/pdf-tools";

    private sealed class FakeStudioCore : IPdfStudioCore
    {
        public Dictionary<string, PdfToolRow> Rows { get; } = new()
        {
            ["pdf-rotate"] = new PdfToolRow(7, 1, 3),
            ["pdf-split"] = new PdfToolRow(7, 1, 2),
        };

        public bool IsBlockShown { get; set; } = true;

        public List<string> Calls { get; } = [];

        public IReadOnlyDictionary<string, string>? Submitted { get; private set; }

        public List<PageStateRecord> State { get; } = [];

        public Dictionary<uint, string[]> Forms { get; } = [];

        public string SaveArgument { get; set; } = "C:\\data\\flash_pdf-tools\\flash-studio-out.pdf\nflash-studio-out.pdf";

        public bool IsSubmitFailing { get; set; }

        public PdfToolRow? FindToolRow(string toolId) => IsBlockShown && Rows.TryGetValue(toolId, out var row) ? row : null;

        public FlashAction ActivateRow(PdfToolRow row, uint actionIndex)
        {
            Calls.Add($"activate {row.Row}/{actionIndex}");
            return new FlashAction(FlashActionKind.Pending, "");
        }

        // Every page is the rotate form unless a test says otherwise.
        public IReadOnlyCollection<string> FormFieldIds(string plugin, uint pageNo) =>
            Forms.TryGetValue(pageNo, out var ids) ? ids : ["file", "angle", "pages", "filename", "mode"];

        public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values)
        {
            Calls.Add($"submit {pageNo}");
            if (IsSubmitFailing)
            {
                throw new FlashException(FlashErrorKind.InvalidArgument, "bad form", "");
            }
            Submitted = values;
        }

        public IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => State;

        public FlashAction PageActivate(string plugin, uint pageNo, uint pick)
        {
            Calls.Add($"pick {pageNo}/{pick}");
            return new FlashAction(FlashActionKind.None, SaveArgument);
        }

        public void PageClose(string plugin, uint pageNo) => Calls.Add($"close {pageNo}");
    }

    private static (PdfStudioDriver Driver, FakeStudioCore Core, FakeTimers Timers, List<FlashAction> Performed) Make()
    {
        var core = new FakeStudioCore();
        var timers = new FakeTimers();
        var performed = new List<FlashAction>();
        var driver = new PdfStudioDriver(core, timers, performed.Add);
        driver.Host();
        return (driver, core, timers, performed);
    }

    private static PdfToolRequest Rotate() => PdfStudioForms.Rotate(@"C:\cache\flash-studio-work.pdf", 2, isClockwise: true);

    [Fact]
    public void Edit_ReadsTheSavedPathOfTheFormItSubmitted()
    {
        var (driver, core, _, performed) = Make();
        PdfToolOutcome? outcome = null;
        driver.Run(Rotate(), o => outcome = o);
        Assert.Single(performed);
        Assert.Equal(["activate 3/0"], core.Calls);

        Assert.False(driver.TakePage("other/plugin", 4));
        Assert.True(driver.TakePage(Plugin + "#browse", 4));
        Assert.Equal("90", core.Submitted!["angle"]);
        Assert.Null(outcome);

        // The submitting state is not an error.
        core.State.Add(new PageStateRecord(3, 0, "", ""));
        driver.OnPageState(Plugin, 4);
        Assert.Null(outcome);

        Assert.True(driver.TakePage(Plugin, 5));
        Assert.True(outcome!.IsSuccess);
        Assert.Equal(@"C:\data\flash_pdf-tools\flash-studio-out.pdf", outcome.OutputPath);
        Assert.Equal(["activate 3/0", "submit 4", "pick 5/0", "close 4"], core.Calls);
    }

    [Fact]
    public void Edit_TakesTheReplysMessageOnce()
    {
        var (driver, _, _, _) = Make();
        driver.Run(Rotate(), _ => { });
        driver.TakePage(Plugin, 4);
        driver.TakePage(Plugin, 5);
        var lines = new List<string>();
        driver.Message += lines.Add;
        Assert.True(driver.TakeMessage("Rotated 1 of 3 page(s)"));
        Assert.False(driver.TakeMessage("someone else's"));
        Assert.Equal(["Rotated 1 of 3 page(s)"], lines);
    }

    [Fact]
    public void Hosted_StrayPagesOfThePluginAreClosed()
    {
        var (driver, core, _, _) = Make();
        Assert.True(driver.TakePage(Plugin, 6));
        Assert.True(driver.TakePage(Plugin, 0));
        Assert.Equal(["close 6"], core.Calls);

        driver.Unhost();
        Assert.Contains("close 1", core.Calls);
        Assert.False(driver.TakePage(Plugin, 7));
    }

    [Fact]
    public void Edit_WaitsForItsOwnFormPastAStrayOne()
    {
        var (driver, core, _, _) = Make();
        PdfToolOutcome? outcome = null;
        driver.Run(Rotate(), o => outcome = o);
        // A late stamp form from an edit given up on has no angle field.
        core.Forms[3] = ["file", "text", "pages", "filename"];
        Assert.True(driver.TakePage(Plugin, 3));
        Assert.Contains("close 3", core.Calls);
        Assert.Null(core.Submitted);
        Assert.True(driver.TakePage(Plugin, 4));
        Assert.Equal("90", core.Submitted!["angle"]);
        driver.TakePage(Plugin, 5);
        Assert.True(outcome!.IsSuccess);
    }

    [Fact]
    public void Edit_ClosesTheFormThatReportedAnError()
    {
        var (driver, core, timers, _) = Make();
        PdfToolOutcome? outcome = null;
        driver.Run(Rotate(), o => outcome = o);
        driver.TakePage(Plugin, 2);
        core.State.Add(new PageStateRecord(1, 2, "Page 9 is outside 1–3", ""));
        driver.OnPageState(Plugin, 3);
        Assert.Null(outcome);
        driver.OnPageState(Plugin, 2);
        Assert.False(outcome!.IsSuccess);
        Assert.Equal("Page 9 is outside 1–3", outcome.Error);
        Assert.Contains("close 2", core.Calls);
        Assert.Empty(timers.Live);
        Assert.False(driver.TakeMessage("late"));
    }

    [Fact]
    public void Edit_WaitsForTheBlockBeforeCallingAToolMissing()
    {
        var (driver, core, _, performed) = Make();
        core.IsBlockShown = false;
        PdfToolOutcome? outcome = null;
        driver.Run(Rotate(), o => outcome = o);
        Assert.Empty(performed);
        Assert.Null(outcome);
        driver.RowsChanged();
        Assert.Empty(performed);
        core.IsBlockShown = true;
        driver.RowsChanged();
        Assert.Single(performed);
        driver.TakePage(Plugin, 1);
        driver.TakePage(Plugin, 2);
        Assert.True(outcome!.IsSuccess);
    }

    [Fact]
    public void Edit_FailsWhenTheToolIsMissing()
    {
        var (driver, _, _, performed) = Make();
        PdfToolOutcome? missing = null;
        driver.Run(PdfStudioForms.Stamp("C:\\w.pdf", "DRAFT", ""), o => missing = o);
        Assert.False(missing!.IsSuccess);
        Assert.Contains("does not offer", missing.Error, StringComparison.Ordinal);
        Assert.Empty(performed);
    }

    [Fact]
    public void Edit_FailsWhenTheSubmitThrows()
    {
        var (driver, core, _, _) = Make();
        PdfToolOutcome? thrown = null;
        core.IsSubmitFailing = true;
        driver.Run(Rotate(), o => thrown = o);
        driver.TakePage(Plugin, 1);
        Assert.Equal("bad form", thrown!.Error);
        Assert.Contains("close 1", core.Calls);
    }

    [Fact]
    public void Edit_FailsWhenTheSaveHasNoPath()
    {
        var (driver, core, _, _) = Make();
        PdfToolOutcome? noPath = null;
        core.SaveArgument = "relative.pdf\nrelative.pdf";
        driver.Run(Rotate(), o => noPath = o);
        driver.TakePage(Plugin, 1);
        driver.TakePage(Plugin, 2);
        Assert.Equal("The PDF tool did not write a file", noPath!.Error);
    }

    [Fact]
    public void Edit_RunsTheNextQueuedOneAfterATimeout()
    {
        var (driver, core, timers, performed) = Make();
        var outcomes = new List<PdfToolOutcome>();
        driver.Run(Rotate(), outcomes.Add);
        driver.Run(PdfStudioForms.Extract("C:\\w.pdf", "1-2"), outcomes.Add);
        Assert.Single(performed);
        var deadline = Assert.Single(timers.Live);
        Assert.Equal(PdfStudioDriver.Deadline, deadline.Delay);
        driver.TakePage(Plugin, 3);
        timers.FireAll();
        Assert.Single(outcomes);
        Assert.Equal("The PDF tool did not answer in time", outcomes[0].Error);
        Assert.Contains("close 3", core.Calls);

        // The queued extract starts right after.
        Assert.Equal(2, performed.Count);
        Assert.Equal("activate 2/0", core.Calls[^1]);
        driver.TakePage(Plugin, 3);
        Assert.Equal("1-2", core.Submitted!["pages"]);
        driver.TakePage(Plugin, 4);
        Assert.Equal(2, outcomes.Count);
        Assert.True(outcomes[1].IsSuccess);
    }

    [Fact]
    public void Cancel_DropsEverythingWithoutCallingBack()
    {
        var (driver, core, timers, _) = Make();
        var calls = 0;
        driver.Run(Rotate(), _ => calls++);
        driver.Run(Rotate(), _ => calls++);
        driver.TakePage(Plugin, 6);
        driver.Cancel();
        Assert.Empty(timers.Live);
        Assert.Contains("close 6", core.Calls);
        // Still hosted: a late result page is closed, not drawn.
        Assert.True(driver.TakePage(Plugin, 7));
        Assert.Contains("close 7", core.Calls);
        timers.FireAll();
        Assert.Equal(0, calls);
    }

    [Fact]
    public void Unhosted_PagesBelongToTheLauncherUnlessAnEditRuns()
    {
        var core = new FakeStudioCore();
        var driver = new PdfStudioDriver(core, new FakeTimers(), _ => { });
        Assert.False(driver.TakePage(Plugin, 1));
        driver.Unhost();
        Assert.Empty(core.Calls);
    }

    [Fact]
    public void Hosted_RefusesPagesOfOtherPlugins()
    {
        var (driver, core, _, _) = Make();
        PdfToolOutcome? outcome = null;
        driver.Run(Rotate(), o => outcome = o);
        Assert.False(driver.TakePage("acme/files", 4));
        Assert.False(driver.TakePage("flash/pdf-tools-extra", 4));
        Assert.False(driver.TakePage("acme/pdf-tools", 4));
        core.State.Add(new PageStateRecord(1, 4, "not ours", ""));
        driver.OnPageState("acme/files", 4);
        Assert.Null(outcome);
        Assert.Null(core.Submitted);
        Assert.Equal(["activate 3/0"], core.Calls);
    }

    [Fact]
    public void SavedPath_TakesOnlyAnAbsolutePathBeforeTheName()
    {
        Assert.Equal(@"C:\d\out.pdf", PdfStudioDriver.SavedPath("C:\\d\\out.pdf\nout.pdf"));
        Assert.Equal(@"\\server\share\o.pdf", PdfStudioDriver.SavedPath(@"\\server\share\o.pdf"));
        Assert.Null(PdfStudioDriver.SavedPath("out.pdf\nout.pdf"));
        Assert.Null(PdfStudioDriver.SavedPath(""));
        Assert.Null(PdfStudioDriver.SavedPath("\nname"));
    }
}
