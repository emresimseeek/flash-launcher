using System.Runtime.CompilerServices;
using System.Text;
using Flash.Core;

namespace Flash.Bridge.Tests;

/// <summary>The Windows PDF studio's edit path on the real core and the shipped pdf-tools plugin: a tool row
/// pushes its form, the form takes the working copy as an attachment path, and the result page's save action
/// hands back the absolute path of the file the plugin wrote.</summary>
public sealed partial class NodePluginTests
{
    private const string PdfTools = "flash/pdf-tools";

    private static readonly TimeSpan _pdfWait = TimeSpan.FromSeconds(20);

    private static string RepoPlugin(string name, [CallerFilePath] string self = "") =>
        Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, "..", "..", "..", "plugins", name));

    // Two letter pages with no cross-reference table: the plugin's parser rebuilds it, as for a damaged file.
    private static byte[] TwoPagePdf() => Encoding.Latin1.GetBytes(string.Join(
        "\n",
        "%PDF-1.4",
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
        "2 0 obj\n<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>\nendobj",
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R >>\nendobj",
        "4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R >>\nendobj",
        "5 0 obj\n<< /Length 26 >>\nstream\nBT 50 700 Td (First) Tj ET\nendstream\nendobj",
        "6 0 obj\n<< /Length 27 >>\nstream\nBT 50 700 Td (Second) Tj ET\nendstream\nendobj",
        "trailer\n<< /Root 1 0 R >>\n%%EOF\n"));

    private static uint ShownPage(CoreEvents events)
    {
        var shown = events.Next<PluginActionEvent>(_pdfWait, e => e.Action.Kind == FlashActionKind.ShowPage);
        Assert.NotNull(shown);
        var parts = shown.Action.Argument.Split('\n');
        Assert.Equal(PdfTools, parts[0]);
        return uint.Parse(parts[1], System.Globalization.CultureInfo.InvariantCulture);
    }

    private static uint RowOf(Core.Core core, ResultBlock block, string toolId) =>
        (uint)Enumerable.Range(0, block.Count).Single(i => core.RowItemKey(block.QueryNo, block.BlockNo, (uint)i).EndsWith("#" + toolId, StringComparison.Ordinal));

    [Fact]
    public void PdfStudioEditsHandBackTheFileThePluginWrote()
    {
        using var events = new CoreEvents();
        var data = SettingsTests.TempDir("node-pdf-studio");
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = data,
            OnEvent = events.Add,
            PluginViews = true,
            Features2 = CoreFeatures2.PluginRichUi,
        });
        core.SetSetting("plugins.node", Quoted(FlashNode()));
        var copy = Path.Combine(SettingsTests.TempDir("node-pdf-studio-plugin"), "pdf-tools");
        CopyTree(RepoPlugin("pdf-tools"), copy);
        core.InstallPlugin(copy);
        var work = Path.Combine(SettingsTests.TempDir("node-pdf-studio-work"), "flash-studio-work.pdf");
        File.WriteAllBytes(work, TwoPagePdf());

        using var block = AnsweredBlock(core, events, PdfTools);
        Assert.Equal(7, block.Count);

        // Rotate page 2: the push answers Pending and the form arrives as a show-page action.
        var push = core.ActivatePluginAction(block.QueryNo, block.BlockNo, RowOf(core, block, "pdf-rotate"), 0);
        var form = push.Kind == FlashActionKind.ShowPage ? uint.Parse(push.Argument.Split('\n')[1], System.Globalization.CultureInfo.InvariantCulture) : ShownPage(events);
        Assert.Equal(PageKind.Form, core.PageGet(PdfTools, form).Info.Kind);
        Assert.Contains(core.PageGet(PdfTools, form).Form, r => r.Id == "angle");
        core.FormSubmit(PdfTools, form, new Dictionary<string, string>
        {
            ["file"] = work,
            ["angle"] = "90",
            ["pages"] = "2",
            ["filename"] = "flash-studio-out.pdf",
        });
        var result = ShownPage(events);
        Assert.True(result > form);
        Assert.StartsWith("Rotated", events.Next<PluginActionEvent>(_pdfWait, e => e.Action.Kind == FlashActionKind.ShowMessage)!.Action.Argument, StringComparison.Ordinal);
        var saved = core.PageActivate(PdfTools, result, 0).Argument.Split('\n');
        Assert.True(Path.IsPathFullyQualified(saved[0]), saved[0]);
        Assert.Equal("flash-studio-out.pdf", saved[1]);
        var rotated = Encoding.Latin1.GetString(File.ReadAllBytes(saved[0]));
        Assert.StartsWith("%PDF-", rotated, StringComparison.Ordinal);
        Assert.Contains("/Rotate 90", rotated, StringComparison.Ordinal);
        _ = core.PageClose(PdfTools, form);

        // Extract text: the text result offers its copy first and the saved file second.
        var textPush = core.ActivatePluginAction(block.QueryNo, block.BlockNo, RowOf(core, block, "pdf-text"), 0);
        var textForm = textPush.Kind == FlashActionKind.ShowPage ? uint.Parse(textPush.Argument.Split('\n')[1], System.Globalization.CultureInfo.InvariantCulture) : ShownPage(events);
        core.FormSubmit(PdfTools, textForm, new Dictionary<string, string> { ["file"] = work, ["pages"] = "" });
        var textResult = ShownPage(events);
        var textFile = core.PageActivate(PdfTools, textResult, 1).Argument.Split('\n')[0];
        var text = File.ReadAllText(textFile, Encoding.UTF8);
        Assert.Contains("--- Page 1 ---", text, StringComparison.Ordinal);
        Assert.Contains("Second", text, StringComparison.Ordinal);
        _ = core.PageClose(PdfTools, textForm);

        // A bad page selector comes back as an error record on the form, and no result page is pushed.
        var badPush = core.ActivatePluginAction(block.QueryNo, block.BlockNo, RowOf(core, block, "pdf-rotate"), 0);
        var badForm = badPush.Kind == FlashActionKind.ShowPage ? uint.Parse(badPush.Argument.Split('\n')[1], System.Globalization.CultureInfo.InvariantCulture) : ShownPage(events);
        core.FormSubmit(PdfTools, badForm, new Dictionary<string, string> { ["file"] = work, ["angle"] = "90", ["pages"] = "9" });
        var deadline = DateTime.UtcNow + _pdfWait;
        IReadOnlyList<PageStateRecord> state = [];
        while (DateTime.UtcNow < deadline && !state.Any(r => r.Kind == 1))
        {
            _ = events.Next<PageStateEvent>(TimeSpan.FromMilliseconds(200));
            state = core.PageState(PdfTools, badForm);
        }
        Assert.Contains(state, r => r.Kind == 1 && r.Text.Contains("outside", StringComparison.Ordinal));
        _ = core.PageClose(PdfTools, badForm);

        // A command scope keeps every tool row, so the studio finds them there too.
        // The first answer may be the base scope's cached rows; the command's own answer marks them stale.
        var first = "";
        var count = 0;
        for (var attempt = 0; attempt < 3 && !first.EndsWith("#pdf-merge", StringComparison.Ordinal); attempt++)
        {
            if (attempt > 0)
            {
                _ = events.Next<ResultsStaleEvent>(_pdfWait);
            }
            using var mergeScope = events.Block(core.Search("", SearchScope.Plugin, plugin: PdfTools + "#merge"));
            count = mergeScope.Count;
            first = count > 0 ? core.RowItemKey(mergeScope.QueryNo, mergeScope.BlockNo, 0) : "";
        }
        Assert.EndsWith("#pdf-merge", first, StringComparison.Ordinal);
        Assert.Equal(7, count);
    }
}
