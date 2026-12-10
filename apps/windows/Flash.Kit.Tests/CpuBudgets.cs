using Flash.Kit.Support;

namespace Flash.Kit.Tests;

// The CPU budgets run with no other test beside them. Tests running in parallel in the same process share
// its garbage collector and the core's caches, and they raise this thread's own CPU time: on a loaded
// machine the rescan median read 219-297 us beside the rest of the suite (over its budget) and 188-219 us
// alone.
[CollectionDefinition(nameof(CpuBudgets), DisableParallelization = true)]
public sealed class CpuBudgets;

/// <summary>The CPU budget tests' one way to time a call: this thread's own CPU time over batches of calls.</summary>
internal static class CpuSampler
{
    // The thread clock counts 100 ns units.
    private const double UnitsPerMicrosecond = 10.0;

    /// <summary>Microseconds per call of <paramref name="samples"/> batches of <paramref name="callsPerSample"/>
    /// calls each, smallest first. The thread clock moves in scheduler ticks (15.6 ms), so a batch has to span
    /// several ticks; a batch inside one tick reads as exactly one tick.</summary>
    public static double[] UsPerCall(Action call, int callsPerSample, int samples)
    {
        var result = new double[samples];
        for (var s = 0; s < samples; s++)
        {
            var before = ThreadCpu.Now();
            for (var i = 0; i < callsPerSample; i++)
            {
                call();
            }
            result[s] = (ThreadCpu.Now() - before) / UnitsPerMicrosecond / callsPerSample;
        }
        Array.Sort(result);
        return result;
    }

    /// <summary>The middle of sorted samples.</summary>
    public static double Median(double[] sorted) => sorted[sorted.Length / 2];
}
