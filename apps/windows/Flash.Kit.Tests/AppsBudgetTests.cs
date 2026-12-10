using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

// The CPU budgets run with no other test beside them. Tests running in parallel in the same process share
// its garbage collector and the core's caches, and they raise this thread's own CPU time: on a loaded
// machine the rescan median read 219-297 us beside the rest of the suite (over its budget) and 188-219 us
// alone.
[CollectionDefinition(nameof(CpuBudgets), DisableParallelization = true)]
public sealed class CpuBudgets;

[Collection(nameof(CpuBudgets))]
public sealed class AppsBudgetTests
{
    // The thread clock moves in scheduler ticks, so each sample times a batch of calls and divides.
    private const int CallsPerSample = 1000;

    // The budgets below are medians of this many samples, so the test keeps that statistic.
    private const int Samples = 5;

    // ceil(baseline median x 1.5): the median of three baseline runs on this PC was 187.5 us.
    private const double UnchangedRescanBudgetUs = 282;

    // ceil(baseline median x 1.5): the median of three baseline runs on this PC was 234.4 us.
    private const double PatchOfOneFamilyBudgetUs = 352;

    [Fact]
    public void RescanOfThreeHundredEntriesIsCheap()
    {
        var entries = ThreeHundredEntries();
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(entries));
        var median = MedianUsPerCall(() => catalog.Apply(Apps.Scan(entries)));
        TestContext.Current.SendDiagnosticMessage($"unchanged rescan of 300: median {median:F1} us");
        Assert.True(median <= UnchangedRescanBudgetUs, $"unchanged rescan of 300 took {median:F1} us > {UnchangedRescanBudgetUs} us");
    }

    [Fact]
    public void PackagePatchOfOneFamilyAmongThreeHundredIsCheap()
    {
        var catalog = new AppCatalog(new FakeCore(), Apps.Own);
        catalog.Apply(Apps.Scan(ThreeHundredEntries()));
        // Each patch changes the family, as an update does, so every one sends a change.
        var reads = new[] { "1.2.3.5", "1.2.3.4" }
            .Select(v => Apps.Read(Apps.Family("Vendor.App0_abc", Apps.Packaged("Vendor.App0_abc!App", "Application 0", v, 0)))).ToArray();
        var next = 0;
        var median = MedianUsPerCall(() => _ = catalog.Patch(reads[next++ % 2]));
        TestContext.Current.SendDiagnosticMessage($"patch of one family among 300: median {median:F1} us");
        Assert.True(median <= PatchOfOneFamilyBudgetUs, $"patch of one family among 300 took {median:F1} us > {PatchOfOneFamilyBudgetUs} us");
    }

    private static AppEntry[] ThreeHundredEntries() => [.. Enumerable.Range(0, 300).Select(i => i % 2 == 0
        ? Apps.Packaged($"Vendor.App{i}_abc!App", $"Application {i}", "1.2.3.4", i)
        : Apps.Classic($@"{{GUID}}\tool{i}.exe", $"Tool {i}", $@"C:\Program Files\Tool{i}\tool{i}.exe", i))];

    private static double MedianUsPerCall(Action call)
    {
        var samples = new List<double>();
        for (var s = 0; s < Samples; s++)
        {
            var before = ThreadCpu.Now();
            for (var i = 0; i < CallsPerSample; i++)
            {
                call();
            }
            samples.Add((ThreadCpu.Now() - before) / 10.0 / CallsPerSample);
        }
        return samples.Order().ElementAt(Samples / 2);
    }
}
