using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Memory;
using Windows.Win32.System.SystemInformation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// Shortcut to frame on a busy PC: people run Flash next to builds, browsers and copies, so an idle
/// number alone says little. Runs only when FLASH_UI_LOAD_REPORT names the report file (the
/// win-ui-load recipe, once before each milestone merge); never part of just check. Every load is
/// made here in .NET, so nothing outside the test process is started.
/// </summary>
public sealed class ShowUnderLoad
{
    private const double MedianBudgetMs = 50;
    private const double TailBudgetMs = 60;

    // One first show and twenty warm ones per phase.
    private const int Shows = 21;

    private const long Chunk = 256L << 20;

    [Fact]
    public void ShortcutToFrameUnderLoad()
    {
        var report = Environment.GetEnvironmentVariable("FLASH_UI_LOAD_REPORT");
        var aumid = Environment.GetEnvironmentVariable("FLASH_UI_APP");
        if (string.IsNullOrEmpty(report) || string.IsNullOrEmpty(aumid))
        {
            return;
        }
        var scratchRoot = Environment.GetEnvironmentVariable("FLASH_UI_SCRATCH");
        Assert.False(string.IsNullOrEmpty(scratchRoot), "FLASH_UI_SCRATCH is not set");
        var work = Environment.GetEnvironmentVariable("FLASH_UI_LOAD_DIR");
        Assert.False(string.IsNullOrEmpty(work), "FLASH_UI_LOAD_DIR is not set");
        var phases = (Environment.GetEnvironmentVariable("FLASH_UI_LOAD_PHASES") ?? "idle cpu memory disk").Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var problem = Preflight.Problem(scratchRoot!);
        Assert.True(problem is null, problem);

        var scratch = Path.Combine(scratchRoot!, "load-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture));
        // The shows are measured with the watchers running: one enabled snippet starts the key watcher
        // beside the clipboard listener.
        Directory.CreateDirectory(scratch);
        using (var core = new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = Path.Combine(scratch, "data"), OnEvent = _ => { } }))
        {
            _ = core.AddSnippet("flhelper", SecondInstance.Keyword, SecondInstance.Text);
        }
        var app = AppUnderTest.Start(aumid, scratch);
        var misses = new List<string>();
        try
        {
            var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
            Assert.True(ready is not null, "no ready line within 10 s");
            AppUnderTest.AssertSafe(ready!);
            Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "no settled line within 30 s");
            var keys = app.WaitForLine("keys watcher=", TimeSpan.FromSeconds(5));
            Assert.True(keys is not null && AppUnderTest.Field(keys, "watcher") != "none", "the key watcher did not start for the load run's snippet");
            Directory.CreateDirectory(work!);
            foreach (var phase in phases)
            {
                using var load = Load.Start(phase, work!);
                var times = MeasureShows(app);
                // A load that died early would leave shows measured on an idle machine under its name.
                load.ThrowIfFailed();
                var warm = times.Skip(1).ToList();
                var line = string.Create(CultureInfo.InvariantCulture,
                    $"{phase} first_ms={times[0]:F1} median_ms={Median(warm):F1} p95_ms={Percentile95(warm):F1} max_ms={warm.Max():F1} shows={times.Count} {load.Notes}");
                Write(report!, line);
                if (Miss(phase, warm) is { } miss)
                {
                    misses.Add(miss);
                    Write(report!, "over budget " + miss);
                }
            }
        }
        finally
        {
            app.Dispose();
            TryDelete(Path.Combine(work!, "load-src.bin"));
            TryDelete(Path.Combine(work!, "load-dst.bin"));
            try
            {
                Directory.Delete(scratch, recursive: true);
            }
            catch (IOException)
            {
                // A file still held by an exiting process; the next run uses a new folder.
            }
        }
        Assert.True(misses.Count == 0, string.Join("; ", misses));
    }

    private static List<double> MeasureShows(AppUnderTest app)
    {
        var times = new List<double>();
        for (var i = 0; i < Shows; i++)
        {
            var before = app.Lines().Count;
            var t0 = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
            var show = app.WaitForLine("show t_handler", TimeSpan.FromSeconds(5), before);
            Assert.True(show is not null, $"show {i}: no frame within 5 s");
            var frame = long.Parse(AppUnderTest.Field(show!, "t_frame")!, CultureInfo.InvariantCulture);
            times.Add((frame - t0) * 1000.0 / Stopwatch.Frequency);
            Thread.Sleep(300);
            // The panel may not be in front under load yet; wait for it before the only key it gets.
            _ = RealAppScenarios.WaitFor(() => app.PanelInFront() ? "yes" : null);
            RealAppScenarios.HideWithEscape(app);
            Thread.Sleep(300);
        }
        return times;
    }

    /// <summary>Why a phase missed the budget, or null; no warm show never reads as a pass.</summary>
    internal static string? Miss(string phase, IReadOnlyList<double> warm)
    {
        if (warm.Count == 0)
        {
            return $"{phase}: no warm shows were measured";
        }
        var over = new List<string>();
        if (Median(warm) > MedianBudgetMs)
        {
            over.Add(string.Create(CultureInfo.InvariantCulture, $"median {Median(warm):F1} ms > {MedianBudgetMs} ms"));
        }
        if (Percentile95(warm) > TailBudgetMs)
        {
            over.Add(string.Create(CultureInfo.InvariantCulture, $"p95 {Percentile95(warm):F1} ms > {TailBudgetMs} ms"));
        }
        return over.Count == 0 ? null : $"{phase}: " + string.Join(", ", over);
    }

    private static double Median(IReadOnlyList<double> values)
    {
        var sorted = values.Order().ToArray();
        return sorted.Length % 2 == 1 ? sorted[sorted.Length / 2] : (sorted[(sorted.Length / 2) - 1] + sorted[sorted.Length / 2]) / 2;
    }

    // Nearest rank: the smallest value with at least 95 % of the shows at or below it.
    private static double Percentile95(IReadOnlyList<double> values)
    {
        var sorted = values.Order().ToArray();
        return sorted[Math.Min(sorted.Length - 1, (int)Math.Ceiling(0.95 * sorted.Length) - 1)];
    }

    private static void Write(string report, string line)
    {
        Console.WriteLine("win-ui-load: " + line);
        File.AppendAllText(report, line + "\n");
    }

    private static void TryDelete(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (IOException)
        {
            // Still held by the copier as it stops; the next run overwrites it.
        }
    }

    /// <summary>One phase's background load, stopped (and its memory and files released) on Dispose.</summary>
    private sealed unsafe class Load : IDisposable
    {
        private readonly CancellationTokenSource _stop = new();
        private readonly List<Thread> _threads = [];
        private Exception? _failure;
        private int _fires;
        private ulong _availableAtFire;
        private long _peakHeld;

        public string Notes => _threads.Count == 0 ? "" : string.Create(CultureInfo.InvariantCulture,
            $"threads={_threads.Count} low_memory_fires={Volatile.Read(ref _fires)} available_mib_at_fire={Volatile.Read(ref _availableAtFire) >> 20} peak_held_mib={Volatile.Read(ref _peakHeld) >> 20}");

        public static Load Start(string phase, string work)
        {
            var load = new Load();
            switch (phase)
            {
                case "idle":
                    break;
                case "cpu":
                    // One busy loop per logical CPU at normal priority.
                    for (var i = 0; i < Environment.ProcessorCount; i++)
                    {
                        load.Run("cpu load", load.Spin);
                    }
                    break;
                case "memory":
                    load.Run("memory load", load.Fill);
                    break;
                case "disk":
                    load.Run("disk load", () => load.Copy(work));
                    break;
                default:
                    throw new ArgumentException($"unknown load phase {phase}", nameof(phase));
            }
            return load;
        }

        // An exception escaping a thread would end the test host before its teardown, leaving the Flash it
        // started holding Alt+Space; so the first failure is kept, the other loads stop, and the test
        // thread reports it.
        private void Run(string name, Action body)
        {
            var thread = new Thread(() =>
            {
                try
                {
                    body();
                }
                catch (Exception e)
                {
                    _ = Interlocked.CompareExchange(ref _failure, e, null);
                    try
                    {
                        _stop.Cancel();
                    }
                    catch (ObjectDisposedException)
                    {
                        // Already stopped and disposed: nothing is left to stop.
                    }
                }
            })
            { IsBackground = true, Name = name };
            _threads.Add(thread);
            thread.Start();
        }

        private void Spin()
        {
            var x = 0UL;
            while (!_stop.IsCancellationRequested)
            {
                x = (x * 6364136223846793005UL) + 1442695040888963407UL;
            }
            GC.KeepAlive(x);
        }

        // Fills memory one 256 MiB chunk at a time, every page written, until Windows signals that
        // available physical memory is low; then everything is released at once and the fill starts
        // again, so the shows meet a machine at the edge of memory without pushing it over.
        private void Fill()
        {
            var notification = PInvoke.CreateMemoryResourceNotification(MEMORY_RESOURCE_NOTIFICATION_TYPE.LowMemoryResourceNotification);
            if (notification.IsNull)
            {
                throw new InvalidOperationException("the low-memory notification was not created");
            }
            var held = new List<nint>();
            try
            {
                while (!_stop.IsCancellationRequested)
                {
                    BOOL low;
                    if (!PInvoke.QueryMemoryResourceNotification(notification, &low))
                    {
                        throw new InvalidOperationException("the low-memory notification was not read");
                    }
                    if (low)
                    {
                        var status = new MEMORYSTATUSEX { dwLength = (uint)sizeof(MEMORYSTATUSEX) };
                        _ = PInvoke.GlobalMemoryStatusEx(&status);
                        _ = Interlocked.Exchange(ref _availableAtFire, status.ullAvailPhys);
                        _ = Interlocked.Increment(ref _fires);
                        Release(held);
                        Thread.Sleep(200);
                        continue;
                    }
                    var block = (byte*)NativeMemory.Alloc((nuint)Chunk);
                    held.Add((nint)block);
                    for (long offset = 0; offset < Chunk; offset += Environment.SystemPageSize)
                    {
                        block[offset] = 1;
                    }
                    var total = held.Count * Chunk;
                    if (total > Volatile.Read(ref _peakHeld))
                    {
                        Volatile.Write(ref _peakHeld, total);
                    }
                }
            }
            finally
            {
                Release(held);
                _ = PInvoke.CloseHandle(notification);
            }
        }

        private static void Release(List<nint> held)
        {
            foreach (var block in held)
            {
                NativeMemory.Free((void*)block);
            }
            held.Clear();
        }

        // A 1 GiB file of random bytes, copied to a second file over and over.
        private void Copy(string work)
        {
            var source = Path.Combine(work, "load-src.bin");
            var target = Path.Combine(work, "load-dst.bin");
            var buffer = new byte[4 << 20];
            using (var file = File.Create(source))
            {
                for (var i = 0; i < 256 && !_stop.IsCancellationRequested; i++)
                {
                    Random.Shared.NextBytes(buffer);
                    file.Write(buffer);
                }
            }
            while (!_stop.IsCancellationRequested)
            {
                using var from = File.OpenRead(source);
                using var to = File.Create(target);
                int read;
                while (!_stop.IsCancellationRequested && (read = from.Read(buffer)) > 0)
                {
                    to.Write(buffer, 0, read);
                }
            }
        }

        /// <summary>Fails the phase when a load thread failed.</summary>
        public void ThrowIfFailed()
        {
            if (Volatile.Read(ref _failure) is { } e)
            {
                throw new InvalidOperationException($"the load stopped early: {e.GetType().Name}: {e.Message}", e);
            }
        }

        public void Dispose()
        {
            _stop.Cancel();
            foreach (var thread in _threads)
            {
                _ = thread.Join(TimeSpan.FromSeconds(30));
            }
            _stop.Dispose();
        }
    }
}
