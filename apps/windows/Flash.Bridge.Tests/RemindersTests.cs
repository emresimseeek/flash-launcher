using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class RemindersTests
{
    private static ResultBlock WaitForBlock(BlockingCollection<FlashEvent> queue, ulong queryNo)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            Assert.True(left > TimeSpan.Zero, "no ResultsEvent within 5 s");
            if (queue.TryTake(out var ev, left) && ev is ResultsEvent results)
            {
                if (results.Block.QueryNo == queryNo)
                {
                    return results.Block;
                }
                results.Block.Dispose();
            }
        }
    }

    [Fact]
    public unsafe void ReminderConstantsAndLayoutMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_REMINDERS, (ulong)CoreFeatures2.Reminders);
        Assert.Equal(1UL, (ulong)CoreFeatures2.Reminders);
        Assert.Equal((uint)FlashScope.Reminders, (uint)SearchScope.Reminders);
        Assert.Equal(42u, (uint)SearchScope.Reminders);
        Assert.Equal((uint)FlashScope.ReminderAdd, (uint)SearchScope.ReminderAdd);
        Assert.Equal(43u, (uint)SearchScope.ReminderAdd);
        Assert.Equal(45, (int)FlashRecordKind.Reminder);
        Assert.Equal(54, (int)NativeMethods.FLASH_PLUGIN_REMINDERS);
        Assert.Equal(55, (int)NativeMethods.FLASH_PLUGIN_REMINDERS_TAIL);
        Assert.Equal(70, (int)Flash.Core.FlashActionKind.CompleteReminder);
        Assert.Equal(71, (int)Flash.Core.FlashActionKind.ReopenReminder);
        Assert.Equal(72, (int)Flash.Core.FlashActionKind.AddReminder);
        Assert.Equal(120, Unsafe.SizeOf<FlashConfig>());
        Assert.Equal(112, (int)Marshal.OffsetOf<FlashConfig>(nameof(FlashConfig.flags2)));
        Assert.Equal(56, Unsafe.SizeOf<FlashReminderRecord>());
        Assert.Equal(56, Unsafe.SizeOf<FlashReminderFeed>());
    }

    [Fact]
    public unsafe void LegacyConfigSizesSucceedAndUnknownFlags2Refused()
    {
        (uint Size, ulong Flags2, FlashStatus Want)[] cases =
        [
            (56u, 1UL << 63, FlashStatus.Ok),
            (112u, 1UL << 63, FlashStatus.Ok),
            (120u, 1UL << 63, FlashStatus.InvalidArgument),
        ];
        foreach (var (size, flags2, want) in cases)
        {
            using var dir = new Scratch($"reminders-cfg-{size}-{(flags2 == 0 ? 0 : 1)}");
            var path = Encoding.UTF8.GetBytes(dir.Path);
            Flash.Core.Native.FlashCore* created = null;
            FlashError* error = null;
            FlashStatus st;
            fixed (byte* d = path)
            {
                var cfg = new FlashConfig
                {
                    struct_size = size,
                    data_dir = new FlashStr { ptr = d, len = (nuint)path.Length },
                    decimal_separator = '.',
                    flags2 = flags2,
                };
                st = NativeMethods.flash_core_new(&cfg, &created, &error);
            }
            Assert.Equal(want, st);
            if (error != null)
            {
                NativeMethods.flash_error_free(error);
            }
            if (created != null)
            {
                NativeMethods.flash_core_free(created);
            }
        }
    }

    [Fact]
    public void SetRemindersSearchActivateAndValidate()
    {
        using var dir = new Scratch("reminders-bridge");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features2 = CoreFeatures2.Reminders });
        core.SetSetting("reminders.enabled", "true");

        core.SetReminders(ReminderFeed.Empty);
        core.SetReminders(new ReminderFeed(
            20_500,
            720u,
            "Inbox",
            [
                new ReminderRecord("r.2", "Done milk", "Home", 20_501, null, IsCompleted: true),
                new ReminderRecord("r.1", "Buy fresh milk", "Groceries", 20_500, (ushort)900, IsCompleted: false),
            ]));

        var qBrowse = core.Search("", scope: SearchScope.Reminders);
        using (var browseBlock = WaitForBlock(queue, qBrowse))
        {
            Assert.Equal(2, browseBlock.Count);
            Assert.Equal("Buy fresh milk", browseBlock.Record(0).Title);
            Assert.Equal("Groceries \u00B7 Today 15:00", browseBlock.Record(0).Subtitle);
            Assert.Equal("Done milk", browseBlock.Record(1).Title);
            Assert.Equal("Home \u00B7 Completed", browseBlock.Record(1).Subtitle);
        }

        var qMilk = core.Search("milk", scope: SearchScope.Reminders);
        using (var milkBlock = WaitForBlock(queue, qMilk))
        {
            Assert.Equal(3, milkBlock.Count);
            var reopen = core.Activate(qMilk, milkBlock.BlockNo, 0, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.ReopenReminder, reopen.Kind);
            Assert.Equal("r.2", reopen.Argument);

            var complete = core.Activate(qMilk, milkBlock.BlockNo, 1, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.CompleteReminder, complete.Kind);
            Assert.Equal("r.1", complete.Argument);

            var add = core.Activate(qMilk, milkBlock.BlockNo, 2, Pick.Primary);
            Assert.Equal(Flash.Core.FlashActionKind.AddReminder, add.Kind);
            Assert.Equal("milk", add.Argument);
        }

        core.SetReminders(ReminderFeed.Empty);
        var qAfter = core.Search("", scope: SearchScope.Reminders);
        using var afterBlock = WaitForBlock(queue, qAfter);
        Assert.Equal(0, afterBlock.Count);

        Assert.Throws<FlashException>(() => core.SetReminders(new ReminderFeed(
            20_500,
            720u,
            "Inbox",
            [new ReminderRecord("BAD", "x", "Inbox")])));
    }
}
