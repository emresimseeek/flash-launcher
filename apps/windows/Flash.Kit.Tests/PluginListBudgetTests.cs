using Flash.Core;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

[Collection(nameof(CpuBudgets))]
public sealed class PluginListBudgetTests
{
    // Enough keystrokes per batch to span several ticks of the thread clock.
    private const int CallsPerSample = 2000;

    // The budget is held against the smallest batch: a busy machine only ever adds time, so the minimum is
    // the reading least moved by whatever else runs.
    private const int Samples = 5;

    // Far more plugins than anyone installs, so a slow keystroke on a real list cannot hide under the budget.
    private const int PluginCount = 1000;

    // ceil(baseline median x 1.5): the median of three baseline runs on this PC was 70.3 us (the others
    // were 62.5 us and 89.8 us).
    private const double KeystrokeBudgetUs = 106;

    // ceil(measured x 1.5) of the bytes one keystroke allocates: 4088 when every row stays (the copy of the
    // shown rows a keystroke compares against), 226 when few do. The count does not depend on the machine's
    // load, so these bounds catch a search that grew heavier even where the CPU budget cannot.
    private const long EveryRowBudgetBytes = 6132;
    private const long FewRowsBudgetBytes = 339;

    // Typing then deleting a word every row matches, and an id narrowing to one row.
    private static readonly string[] _manyRows = ["t", "to", "too", "tool", "tools", "tool", "too", "to"];
    private static readonly string[] _fewRows = ["plugin-7", "plugin-77", "plugin-777", "plugin-77"];

    [Fact]
    public void AKeystrokeThatKeepsEveryRowIsCheap() => AssertCheap(_manyRows, "every row", EveryRowBudgetBytes);

    [Fact]
    public void AKeystrokeThatKeepsFewRowsIsCheap() => AssertCheap(_fewRows, "few rows", FewRowsBudgetBytes);

    private static void AssertCheap(string[] queries, string what, long budgetBytes)
    {
        var list = ThousandPlugins();
        var next = 0;
        void Keystroke() => _ = list.SetQuery(queries[next++ % queries.Length]);

        // Every query once, so a first call's own costs stay out of both readings.
        for (var i = 0; i < queries.Length; i++)
        {
            Keystroke();
        }
        var bytesBefore = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < CallsPerSample; i++)
        {
            Keystroke();
        }
        var bytes = (GC.GetAllocatedBytesForCurrentThread() - bytesBefore) / CallsPerSample;

        var fastest = CpuSampler.UsPerCall(Keystroke, CallsPerSample, Samples)[0];
        if (fastest > KeystrokeBudgetUs)
        {
            // One more reading before failing: a burst from another process can cover every batch of one.
            fastest = CpuSampler.UsPerCall(Keystroke, CallsPerSample, Samples)[0];
        }

        TestContext.Current.SendDiagnosticMessage($"plugin search keystroke over {PluginCount}, {what}: fastest {fastest:F1} us, {bytes} bytes");
        Assert.True(fastest <= KeystrokeBudgetUs, $"plugin search keystroke over {PluginCount}, {what}, took {fastest:F1} us > {KeystrokeBudgetUs} us");
        Assert.True(bytes <= budgetBytes, $"plugin search keystroke over {PluginCount}, {what}, allocated {bytes} bytes > {budgetBytes}");
    }

    private static PluginListModel ThousandPlugins()
    {
        var list = new PluginListModel();
        list.SetPlugins([.. Enumerable.Range(0, PluginCount).Select(i => new InstalledPlugin(
            PluginState.Ready, false, $"author{i % 37}/plugin-{i}", $"Plugin {i} Tools", $"kw{i}",
            $"Does thing number {i} for the user", $@"C:\plugins\{i}", "", "", Author: $"Author {i % 37}"))]);
        return list;
    }
}
