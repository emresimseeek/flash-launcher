using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class SysTests
{
    [Fact]
    public void FeatureBitsMatchHeader()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_PROCESSES, (ulong)CoreFeatures.Processes);
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_AUDIO_DEVICES, (ulong)CoreFeatures.AudioDevices);
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_TIMERS, (ulong)CoreFeatures.Timers);
    }

    [Fact]
    public void ProcessesAudioAndTimersRoundTrip()
    {
        using var dir = new Scratch("sys-cs");
        var sync = new object();
        var blocks = new Dictionary<ulong, ResultBlock>();
        using var gate = new ManualResetEventSlim(false);
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = ev =>
            {
                if (ev is ResultsEvent r)
                {
                    lock (sync)
                    {
                        if (blocks.TryGetValue(r.Block.QueryNo, out var prev))
                        {
                            prev.Dispose();
                        }
                        blocks[r.Block.QueryNo] = r.Block;
                        gate.Set();
                    }
                }
            },
            Features = CoreFeatures.Processes | CoreFeatures.AudioDevices | CoreFeatures.Timers
        });

        ResultBlock WaitBlock(ulong q)
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (true)
            {
                lock (sync)
                {
                    if (blocks.Remove(q, out var block))
                    {
                        return block;
                    }
                    gate.Reset();
                }
                var remaining = deadline - DateTime.UtcNow;
                Assert.True(remaining > TimeSpan.Zero && gate.Wait(remaining, TestContext.Current.CancellationToken));
            }
        }

        core.SetProcesses([
            new ProcessRecord(42, 1000, 312UL * 1024 * 1024, "node", "", [3000]),
        ]);
        var procQ = core.Search("3000", SearchScope.Processes);
        using (var procBlock = WaitBlock(procQ))
        {
            Assert.Equal(1, procBlock.Count);
            var procAct = core.Activate(procQ, procBlock.BlockNo, 0);
            Assert.Equal(new Flash.Core.FlashAction(Flash.Core.FlashActionKind.QuitProcess, "42.1000"), procAct);
        }

        core.SetAudioDevices([
            new AudioDeviceRecord("uid-1", "Speakers", AudioDirections.Output, AudioTransport.BuiltIn, AudioDeviceFlags.DefaultOutput),
        ]);
        var audioQ = core.Search("", SearchScope.AudioOutput);
        using (var audioBlock = WaitBlock(audioQ))
        {
            var audioAct = core.Activate(audioQ, audioBlock.BlockNo, 0);
            Assert.Equal(new Flash.Core.FlashAction(Flash.Core.FlashActionKind.SetAudioDevice, "output\nuid-1"), audioAct);
        }

        var timerQ = core.Search("timer 10m tea", SearchScope.Root);
        using (var timerBlock = WaitBlock(timerQ))
        {
            var timerAct = core.Activate(timerQ, timerBlock.BlockNo, 0);
            Assert.Equal(new Flash.Core.FlashAction(Flash.Core.FlashActionKind.TimersChanged, ""), timerAct);
        }
        var timers = core.TimerList();
        Assert.Single(timers);
        Assert.Equal("10m", timers[0].ShortText);
        core.EditTimer(timers[0].Id, TimerEdit.Stop);
        Assert.Empty(core.TimerList());
        lock (sync)
        {
            foreach (var b in blocks.Values)
            {
                b.Dispose();
            }
            blocks.Clear();
        }
    }
}
