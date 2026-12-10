using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices.ComTypes;
using Windows.Win32;
using Windows.Win32.System.Threading;

namespace Flash.UiTests;

/// <summary>
/// The cost of the clipboard listener and the key watcher, measured on helper instances: idle with the
/// watchers on and off, typing, copies, expansion latency and memory over many copies and expansions.
/// </summary>
public sealed partial class RealAppScenarios
{
    // Sanity ceilings: the committed budgets come from three full runs (ceil(median x 1.5), never
    // above these) and only ever tighten.
    private const double WatchersOnMinusOffBudgetMs = 90;
    private const int IdleWindows = 6;
    private const double TypingCpuPerKeyBudgetUs = 100;
    private const double KeyLatencyMedianBudgetUs = 1000;
    private const double TargetDelayBudgetUs = 100;
    private const double MouseMoveKeyThreadBudgetMs = 50;
    private const double TextReadBudgetMs = 16;
    private const double PngReadBudgetMs = 50;
    private const double PngTotalBudgetMs = 500;
    private const double ExpansionBudgetMs = 20;
    private const double CopiesAndExpansionsGrowthBudgetMiB = 2;

    private const int TypedKeys = 3000;
    private const int DelayKeys = 1000;
    private const int KeyGapMs = 5;

    // Rare combos, one per helper, so no two instances ever hold the same one and none holds Alt+Space.
    private const string HelperOnCombo = "ctrl+alt+shift+F6";
    private const string HelperOffCombo = "ctrl+alt+shift+F5";

    private static string HelperScratch(string name) => Path.Combine(_scratchRoot!, $"{_runStamp}-{name}");

    // Both helpers are read in the same 10 s windows, so whatever else the PC does lands on both.
    private static string IdleWatchersOnVsOff(Suite suite)
    {
        suite.QuitMain();
        var onScratch = HelperScratch("idle-on");
        var offScratch = HelperScratch("idle-off");
        using var on = SecondInstance.Start(suite.Aumid, onScratch, HelperOnCombo, watchers: true, extra: "--files off");
        using var off = SecondInstance.Start(suite.Aumid, offScratch, HelperOffCombo, watchers: false, extra: "--files off");
        try
        {
            Thread.Sleep(TimeSpan.FromSeconds(5));
            double sumOn = 0, sumOff = 0, worstOn = 0, worstOff = 0;
            ulong cyclesOn = 0, cyclesOff = 0;
            var lastOn = ProcessMetrics.Read(on.Pid);
            var lastOff = ProcessMetrics.Read(off.Pid);
            for (var i = 0; i < IdleWindows; i++)
            {
                Thread.Sleep(TimeSpan.FromSeconds(10));
                var nowOn = ProcessMetrics.Read(on.Pid);
                var nowOff = ProcessMetrics.Read(off.Pid);
                var msOn = (nowOn.CpuTicks100ns - lastOn.CpuTicks100ns) / 10_000.0;
                var msOff = (nowOff.CpuTicks100ns - lastOff.CpuTicks100ns) / 10_000.0;
                sumOn += msOn;
                sumOff += msOff;
                worstOn = Math.Max(worstOn, msOn);
                worstOff = Math.Max(worstOff, msOff);
                cyclesOn += nowOn.Cycles - lastOn.Cycles;
                cyclesOff += nowOff.Cycles - lastOff.Cycles;
                lastOn = nowOn;
                lastOff = nowOff;
            }
            var privateOn = lastOn.PrivateUsage / MiB;
            var privateOff = lastOff.PrivateUsage / MiB;
            var details = string.Create(CultureInfo.InvariantCulture,
                $"on_minus_off_ms={sumOn - sumOff:F1} on_ms={sumOn:F1} off_ms={sumOff:F1} worst_on_ms={worstOn:F1} worst_off_ms={worstOff:F1} cycles_on={cyclesOn} cycles_off={cyclesOff} private_on_mib={privateOn:F1} private_off_mib={privateOff:F1}");
            Assert.True(sumOn - sumOff <= WatchersOnMinusOffBudgetMs, $"watchers on cost {sumOn - sumOff:F1} ms more than off over six 10 s windows > {WatchersOnMinusOffBudgetMs} ms ({details})");
            Assert.True(worstOn <= IdleCpuBudgetMs && worstOff <= IdleCpuBudgetMs, $"a helper used more than {IdleCpuBudgetMs} ms in a 10 s window ({details})");
            Assert.True(privateOn <= FootprintCeilingMiB && privateOff <= FootprintCeilingMiB, $"a helper's private bytes passed the {FootprintCeilingMiB} MiB ceiling ({details})");
            return details;
        }
        finally
        {
            on.Dispose();
            off.Dispose();
            SecondInstance.Remove(onScratch);
            SecondInstance.Remove(offScratch);
        }
    }

    // One helper on one folder, three ways in turn: watchers on, off, and on with a key thread that
    // stalls 50 ms per key, which must never slow the typing itself.
    private static string TypingCost(Suite suite)
    {
        var scratch = HelperScratch("typing");
        var details = new List<string>();
        double delayOn, delayOff, delayStalled;
        try
        {
            using (var edit = TestWindow.Edit())
            {
                using (var on = SecondInstance.Start(suite.Aumid, scratch, HelperOnCombo, watchers: true))
                {
                    FocusEdit(edit);
                    var mark = on.Lines().Count;
                    var keyThread = KeyThreadOf(on);
                    var threadBefore = ThreadTicks(keyThread);
                    var before = ProcessMetrics.Read(on.Pid);
                    var sent = TypeLetters(edit, TypedKeys);
                    Assert.True(WaitFor(() => on.Lines().Skip(mark).Count(l => l.StartsWith("keys t_input=", StringComparison.Ordinal)) >= TypedKeys ? "yes" : null, TimeSpan.FromSeconds(10)) is not null,
                        "the key watcher did not see every typed key within 10 s");
                    var after = ProcessMetrics.Read(on.Pid);
                    // The key thread's own share, so a miss names where the time went.
                    var keyThreadUs = (ThreadTicks(keyThread) - threadBefore) / 10.0;
                    _ = PInvoke.CloseHandle(keyThread);
                    var cpuUs = (after.CpuTicks100ns - before.CpuTicks100ns) / 10.0;
                    var inputs = on.Lines().Skip(mark).Where(l => l.StartsWith("keys t_input=", StringComparison.Ordinal))
                        .Select(l => long.Parse(AppUnderTest.Field(l, "t_input")!, CultureInfo.InvariantCulture)).Take(TypedKeys).ToList();
                    var latency = inputs.Zip(sent, (got, at) => (got - at) * 1e6 / Stopwatch.Frequency).Order().ToList();
                    var perKey = cpuUs / TypedKeys;
                    details.Add(string.Create(CultureInfo.InvariantCulture,
                        $"cpu_us_per_key={perKey:F1} key_thread_us_per_key={keyThreadUs / TypedKeys:F1} cpu_ms={cpuUs / 1000:F1} cycles={after.Cycles - before.Cycles} latency_us_min={latency[0]:F0} latency_us_median={latency[latency.Count / 2]:F0} latency_us_max={latency[^1]:F0}"));
                    Assert.True(perKey <= TypingCpuPerKeyBudgetUs, $"typing cost {perKey:F1} us of Flash CPU per key > {TypingCpuPerKeyBudgetUs} us ({details[^1]})");
                    Assert.True(latency[latency.Count / 2] <= KeyLatencyMedianBudgetUs, $"median key latency {latency[latency.Count / 2]:F0} us > {KeyLatencyMedianBudgetUs} us");
                    delayOn = TargetDelay(edit);
                    details.Add(MouseMoveCost(on));
                }
                using (var off = SecondInstance.Start(suite.Aumid, scratch, HelperOnCombo, watchers: false, snippet: false))
                {
                    FocusEdit(edit);
                    delayOff = TargetDelay(edit);
                }
                using (var stalled = SecondInstance.Start(suite.Aumid, scratch, HelperOnCombo, watchers: true, snippet: false, extra: "--probe-stall-keys 50"))
                {
                    // A stall switch the app ignored would make stalled minus on pass on nothing.
                    var keys = stalled.Lines().LastOrDefault(l => l.StartsWith("keys watcher=", StringComparison.Ordinal));
                    Assert.True(keys is not null && AppUnderTest.Field(keys, "stall_ms") == "50", $"the stalled helper's key thread does not stall ({keys})");
                    FocusEdit(edit);
                    delayStalled = TargetDelay(edit);
                }
            }
        }
        finally
        {
            // Also after a failed assert: the folder holds a helper's data.
            SecondInstance.Remove(scratch);
        }
        details.Add(string.Create(CultureInfo.InvariantCulture, $"delay_us_on={delayOn:F0} delay_us_off={delayOff:F0} delay_us_stalled={delayStalled:F0}"));
        Assert.True(delayOn - delayOff <= TargetDelayBudgetUs, $"the watcher delays typing by {delayOn - delayOff:F0} us > {TargetDelayBudgetUs} us ({string.Join(' ', details)})");
        Assert.True(delayStalled - delayOn <= TargetDelayBudgetUs, $"a stalled key thread delays typing by {delayStalled - delayOn:F0} us > {TargetDelayBudgetUs} us ({string.Join(' ', details)})");
        return string.Join(' ', details);
    }

    private static void FocusEdit(TestWindow edit)
    {
        Assert.True(edit.BringToFront(), "the test's edit window did not come to the front");
        Assert.True(PInvoke.GetForegroundWindow() == edit.Handle, "the test's edit window is not in front before typing");
    }

    // Letters only, as virtual keys a keyboard sends, so no keyword is ever typed; the clock is read
    // right before each key's SendInput. The owner is at this PC: every key first checks that the test's
    // edit is still in front and that no key is held, so a focus steal or a held Win or Ctrl stops the
    // step before a letter reaches another app or becomes a shortcut.
    private static List<long> TypeLetters(TestWindow edit, int count)
    {
        var sent = new List<long>(count);
        for (var i = 0; i < count; i++)
        {
            if (PInvoke.GetForegroundWindow() != edit.Handle)
            {
                Assert.Fail($"the test's edit window lost the foreground after {i} keys; typing stopped");
            }
            if (KeySender.HeldKey() is { } held)
            {
                Assert.Fail($"key {held} is held after {i} keys; typing stopped");
            }
            sent.Add(Stopwatch.GetTimestamp());
            KeySender.Press((Windows.Win32.UI.Input.KeyboardAndMouse.VIRTUAL_KEY)('A' + (i % 26)));
            Thread.Sleep(KeyGapMs);
        }
        return sent;
    }

    // The median time from SendInput to the edit's own key-down message, over a thousand keys.
    private static double TargetDelay(TestWindow edit)
    {
        _ = edit.TakeKeyDowns();
        var sent = TypeLetters(edit, DelayKeys);
        _ = WaitFor(() => edit.KeyDownCount >= DelayKeys ? "yes" : null, TimeSpan.FromSeconds(10));
        var received = edit.TakeKeyDowns();
        Assert.True(received.Count >= DelayKeys, $"the edit received {received.Count} of {DelayKeys} key-downs");
        var delays = received.Zip(sent, (got, at) => (got - at) * 1e6 / Stopwatch.Frequency).Order().ToList();
        return delays[delays.Count / 2];
    }

    // The key thread also watches the mouse for clicks; ten seconds of moves must cost it little.
    private static unsafe string MouseMoveCost(AppUnderTest helper)
    {
        var line = helper.Lines().LastOrDefault(l => l.StartsWith("keys watcher=", StringComparison.Ordinal));
        var id = line is null ? null : AppUnderTest.Field(line, "thread");
        Assert.True(uint.TryParse(id, NumberStyles.None, CultureInfo.InvariantCulture, out var thread), "no key thread id in the timing file");
        var handle = PInvoke.OpenThread(THREAD_ACCESS_RIGHTS.THREAD_QUERY_LIMITED_INFORMATION, false, thread);
        Assert.False(handle.IsNull, "the key thread could not be opened");
        try
        {
            var before = ThreadTicks(handle);
            var watch = Stopwatch.StartNew();
            var step = 0;
            while (watch.Elapsed < TimeSpan.FromSeconds(10))
            {
                // Back and forth, so the pointer stays where it was.
                KeySender.MoveBy((step++ % 2 == 0) ? 3 : -3, 0);
                Thread.Sleep(KeyGapMs);
            }
            var ms = (ThreadTicks(handle) - before) / 10_000.0;
            Assert.True(ms <= MouseMoveKeyThreadBudgetMs, $"the key thread used {ms:F1} ms over 10 s of mouse moves > {MouseMoveKeyThreadBudgetMs} ms");
            return string.Create(CultureInfo.InvariantCulture, $"mouse_moves_key_thread_ms={ms:F1}");
        }
        finally
        {
            _ = PInvoke.CloseHandle(handle);
        }
    }

    // The helper's key thread, opened for its times; the caller closes it.
    private static Windows.Win32.Foundation.HANDLE KeyThreadOf(AppUnderTest helper)
    {
        var line = helper.Lines().LastOrDefault(l => l.StartsWith("keys watcher=", StringComparison.Ordinal));
        var id = line is null ? null : AppUnderTest.Field(line, "thread");
        Assert.True(uint.TryParse(id, NumberStyles.None, CultureInfo.InvariantCulture, out var thread), "no key thread id in the timing file");
        var handle = PInvoke.OpenThread(THREAD_ACCESS_RIGHTS.THREAD_QUERY_LIMITED_INFORMATION, false, thread);
        Assert.False(handle.IsNull, "the key thread could not be opened");
        return handle;
    }

    private static unsafe long ThreadTicks(Windows.Win32.Foundation.HANDLE thread)
    {
        FILETIME created, exited, kernel, user;
        Assert.True(PInvoke.GetThreadTimes(thread, &created, &exited, &kernel, &user), "GetThreadTimes failed");
        static long Ticks(FILETIME t) => (long)(((ulong)(uint)t.dwHighDateTime << 32) | (uint)t.dwLowDateTime);
        return Ticks(kernel) + Ticks(user);
    }

    // The copy, expansion and memory steps share one helper, started here and ended after the memory step.
    private static string CopyCost(Suite suite)
    {
        var scratch = HelperScratch("copies");
        suite.Helper = SecondInstance.Start(suite.Aumid, scratch, HelperOnCombo, watchers: true);
        suite.HelperScratch = scratch;
        var helper = suite.Helper;
        var clipboard = suite.Clipboard;
        var png = clipboard.Invoke(() => clipboard.Register("PNG"));
        var details = new List<string>();
        var random = new Random(15);
        var cases = new (string Name, int Count, Func<int, (uint Format, byte[] Data)> Make, double? ReadBudget, double? TotalBudget)[]
        {
            ("text_1k", 5, i => (Kit.Paste.StandardFormats.UnicodeText, TestText(1024, i)), null, null),
            ("text_1m", 5, i => (Kit.Paste.StandardFormats.UnicodeText, TestText(1 << 20, i)), TextReadBudgetMs, null),
            ("png_5m", 5, i => (png, NoisePng(random)), PngReadBudgetMs, PngTotalBudgetMs),
            ("dibv5_20m", 1, _ => (Kit.Paste.StandardFormats.DibV5, NoiseDibV5(random, 2240, 2240)), null, null),
        };
        foreach (var (name, count, make, readBudget, totalBudget) in cases)
        {
            var reads = new List<double>();
            var opens = new List<double>();
            var totals = new List<double>();
            var cpu = new List<double>();
            for (var i = 0; i < count; i++)
            {
                var (format, data) = make(i);
                var mark = helper.Lines().Count;
                var before = ProcessMetrics.Read(helper.Pid);
                WriteFormat(clipboard, format, data);
                var line = helper.WaitForLine("clip t_update=", TimeSpan.FromSeconds(5), mark);
                Assert.True(line is not null, $"{name}: no clip line within 5 s");
                var after = ProcessMetrics.Read(helper.Pid);
                long F(string key) => long.Parse(AppUnderTest.Field(line!, key)!, CultureInfo.InvariantCulture);
                reads.Add((F("t_read") - F("t_capture")) * 1000.0 / Stopwatch.Frequency);
                opens.Add((F("t_open") - F("t_capture")) * 1000.0 / Stopwatch.Frequency);
                totals.Add((F("t_done") - F("t_capture")) * 1000.0 / Stopwatch.Frequency);
                cpu.Add((after.CpuTicks100ns - before.CpuTicks100ns) / 10_000.0);
                Assert.True(AppUnderTest.Field(line!, "skipped") == "-", $"{name}: the copy was skipped ({AppUnderTest.Field(line!, "skipped")})");
            }
            reads.Sort();
            totals.Sort();
            var read = reads[^1];
            var total = totals[^1];
            details.Add(string.Create(CultureInfo.InvariantCulture, $"{name}_read_ms_max={read:F1} {name}_open_ms_max={opens.Max():F1} {name}_total_ms_max={total:F1} {name}_cpu_ms_max={cpu.Max():F1}"));
            if (readBudget is { } r)
            {
                Assert.True(read <= r, $"{name}: clipboard read {read:F1} ms > {r} ms (reads {string.Join(",", reads.Select(x => x.ToString("F1", CultureInfo.InvariantCulture)))}; opens {string.Join(",", opens.Select(x => x.ToString("F1", CultureInfo.InvariantCulture)))}; {string.Join(' ', details)})");
            }
            if (totalBudget is { } t)
            {
                Assert.True(total <= t, $"{name}: capture {total:F1} ms > {t} ms");
            }
        }
        return string.Join(' ', details);
    }

    private static void WriteFormat(TestClipboard clipboard, uint format, byte[] data) => clipboard.Invoke(() =>
    {
        Assert.True(clipboard.OpenWithRetries(), "the test could not open the clipboard");
        try
        {
            Assert.True(clipboard.Empty(), "the test could not empty the clipboard");
            Assert.True(clipboard.Put(format, data), "the test could not write its copy");
            Assert.True(clipboard.Put(clipboard.Ids.Cloud, Kit.Paste.ClipFormats.Dword(0)), "the test could not keep its copy out of cloud sync");
        }
        finally
        {
            clipboard.Close();
        }
        return true;
    });

    // Distinct text of about the given size in bytes (UTF-16, NUL-terminated).
    private static byte[] TestText(int bytes, int index)
    {
        var chars = (bytes / 2) - 1;
        var head = $"flcost-{index}-";
        var text = head + new string('x', Math.Max(0, chars - head.Length));
        return System.Text.Encoding.Unicode.GetBytes(text + "\0");
    }

    // Noise does not compress, so the PNG is about as large as its pixels.
    private static byte[] NoisePng(Random random)
    {
        var dib = NoiseDib(random, 1150, 1100, v5: false);
        return Kit.Clipboard.DibPng.Encode(dib) ?? throw new InvalidOperationException("the test PNG could not be made");
    }

    private static byte[] NoiseDibV5(Random random, int width, int height) => NoiseDib(random, width, height, v5: true);

    // A 32 bpp bottom-up DIB: a 40-byte header, or a 124-byte V5 header with its masks and sRGB.
    private static byte[] NoiseDib(Random random, int width, int height, bool v5)
    {
        var header = v5 ? 124 : 40;
        var pixels = width * height * 4;
        var dib = new byte[header + pixels];
        var span = dib.AsSpan();
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(span[0..], header);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(span[4..], width);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(span[8..], height);
        System.Buffers.Binary.BinaryPrimitives.WriteInt16LittleEndian(span[12..], 1);
        System.Buffers.Binary.BinaryPrimitives.WriteInt16LittleEndian(span[14..], 32);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(span[16..], v5 ? 3 : 0);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(span[20..], pixels);
        if (v5)
        {
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[40..], 0x00FF0000);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[44..], 0x0000FF00);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[48..], 0x000000FF);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[52..], 0xFF000000);
            // "sRGB" as the colour space; the intent is "images".
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[56..], 0x73524742);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(span[108..], 4);
        }
        random.NextBytes(span[header..]);
        return dib;
    }

    // The keyword typed as Unicode text into the test's own edit; the clock is read right before the
    // keyword's last key.
    private static string ExpansionLatency(Suite suite)
    {
        var helper = suite.Helper ?? throw new InvalidOperationException("the copy step did not start the helper");
        // The copy step left a 20 MB bitmap on the clipboard; each expansion would save and restore it.
        suite.Clipboard.WriteTestText($"flexpand-{_runStamp}");
        using var edit = TestWindow.Edit();
        var first = Expansions(helper, edit, 10);
        Assert.True(first.Median <= ExpansionBudgetMs, $"expansion median {first.Median:F1} ms to Ctrl+V > {ExpansionBudgetMs} ms ({first.Details})");
        // Power throttling may slow a process that sat in the background: reported, not gated.
        Thread.Sleep(TimeSpan.FromSeconds(60));
        var later = Expansions(helper, edit, 10);
        return string.Create(CultureInfo.InvariantCulture, $"{first.Details} after_background_median_ms={later.Median:F1}");
    }

    private static (double Median, string Details) Expansions(AppUnderTest helper, TestWindow edit, int count)
    {
        var toCtrlV = new List<double>();
        var handOff = new List<double>();
        var erase = new List<double>();
        for (var i = 0; i < count; i++)
        {
            // A single-line edit takes no more text than fits its width.
            edit.Clear();
            FocusEdit(edit);
            var mark = helper.Lines().Count;
            KeySender.TypeKeys(SecondInstance.Keyword[..^1], edit.Handle);
            var last = Stopwatch.GetTimestamp();
            KeySender.TypeKeys(SecondInstance.Keyword[^1..], edit.Handle);
            var line = helper.WaitForLine("expand erase=", TimeSpan.FromSeconds(2), mark);
            Assert.True(line is not null, $"expansion {i + 1}: no expand line within 2 s");
            long F(string key) => long.Parse(AppUnderTest.Field(line!, key)!, CultureInfo.InvariantCulture);
            toCtrlV.Add((F("t_ctrlv") - last) * 1000.0 / Stopwatch.Frequency);
            handOff.Add((F("t_job") - F("t_key")) * 1000.0 / Stopwatch.Frequency);
            erase.Add((F("t_erase") - F("t_job")) * 1000.0 / Stopwatch.Frequency);
            Assert.True(WaitFor(() => edit.Text().EndsWith(SecondInstance.Text, StringComparison.Ordinal) ? "yes" : null) is not null,
                $"expansion {i + 1}: the edit does not end with the snippet text");
            // The restore runs 300 ms after the paste; the next keyword waits for it.
            Thread.Sleep(600);
        }
        toCtrlV.Sort();
        handOff.Sort();
        erase.Sort();
        var median = toCtrlV[toCtrlV.Count / 2];
        return (median, string.Create(CultureInfo.InvariantCulture,
            $"to_ctrlv_ms_median={median:F1} to_ctrlv_ms_max={toCtrlV[^1]:F1} handoff_ms_median={handOff[handOff.Count / 2]:F2} erase_ms_median={erase[erase.Count / 2]:F2}"));
    }

    private static string MemoryAfter100CopiesAnd100Expansions(Suite suite)
    {
        var helper = suite.Helper ?? throw new InvalidOperationException("the copy step did not start the helper");
        try
        {
            using var edit = TestWindow.Edit();
            Thread.Sleep(TimeSpan.FromSeconds(5));
            var before = ProcessMetrics.Read(helper.Pid);
            for (var i = 0; i < 100; i++)
            {
                var mark = helper.Lines().Count;
                suite.Clipboard.WriteTestText($"flmem-{i}-{_runStamp}");
                var line = helper.WaitForLine("clip t_update=", TimeSpan.FromSeconds(5), mark);
                Assert.True(line is not null, $"copy {i + 1}: no clip line within 5 s");
                // A skipped copy does no work, so the growth bound would pass on nothing.
                Assert.True(AppUnderTest.Field(line!, "skipped") == "-", $"copy {i + 1}: the copy was skipped ({AppUnderTest.Field(line!, "skipped")})");
            }
            _ = Expansions(helper, edit, 100);
            Thread.Sleep(TimeSpan.FromSeconds(5));
            var after = ProcessMetrics.Read(helper.Pid);
            var growth = ((double)after.PrivateUsage - before.PrivateUsage) / MiB;
            var details = string.Create(CultureInfo.InvariantCulture, $"growth_mib={growth:F2} per_cycle_kib={growth * 1024 / 200:F1} private_mib={after.PrivateUsage / MiB:F1}");
            Assert.True(growth <= CopiesAndExpansionsGrowthBudgetMiB, $"private bytes grew {growth:F2} MiB over 100 copies and 100 expansions > {CopiesAndExpansionsGrowthBudgetMiB} MiB ({details})");
            return details;
        }
        finally
        {
            suite.QuitHelper();
        }
    }
}
