using Flash.Kit.Apps;

namespace Flash.Kit.Tests;

[Collection(nameof(CpuBudgets))]
public sealed class AppsBudgetTests
{
    // Enough calls per batch to span several ticks of the thread clock.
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

    private static double MedianUsPerCall(Action call) => CpuSampler.Median(CpuSampler.UsPerCall(call, CallsPerSample, Samples));
}
