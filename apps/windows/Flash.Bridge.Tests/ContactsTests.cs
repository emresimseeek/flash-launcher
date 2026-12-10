using System.Collections.Concurrent;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class ContactsTests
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
    public void ContactConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_CONTACTS, (ulong)CoreFeatures.Contacts);
        Assert.Equal(1UL << 62, (ulong)CoreFeatures.Contacts);
        Assert.Equal((uint)FlashScope.Contacts, (uint)SearchScope.Contacts);
        Assert.Equal(41u, (uint)SearchScope.Contacts);
        Assert.Equal(44, (int)FlashRecordKind.Contact);
        Assert.Equal(53, (int)NativeMethods.FLASH_PLUGIN_CONTACTS);
        Assert.Equal(NativeMethods.FLASH_CONTACT_VALUE_EMAIL, (uint)ContactValueKind.Email);
        Assert.Equal(NativeMethods.FLASH_CONTACT_VALUE_PHONE, (uint)ContactValueKind.Phone);
    }

    [Fact]
    public void SetContactsSearchActivateAndValidate()
    {
        using var dir = new Scratch("contacts-bridge");
        using var queue = new BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = queue.Add, Features = CoreFeatures.Contacts });
        core.SetSetting("contacts.enabled", "true");

        core.SetContacts(Array.Empty<ContactRecord>());
        core.SetContacts(
        [
            new ContactRecord(
                "c1.e0",
                "Ada Lovelace",
                "ada@example.com",
                ContactValueKind.Email,
                Organization: "Analytical",
                Nickname: "Ada",
                Label: "Work"),
            new ContactRecord(
                "c1.p0",
                "Ada Lovelace",
                "+1 (555) 123-4567",
                ContactValueKind.Phone,
                Label: "Mobile"),
        ]);

        var queryNo = core.Search("ada", scope: SearchScope.Contacts);
        using var block = WaitForBlock(queue, queryNo);
        Assert.Equal(2, block.Count);
        var first = block.Record(0);
        Assert.Equal((ushort)FlashRecordKind.Contact, first.Kind);
        Assert.Equal("Ada Lovelace", first.Title);
        Assert.Equal("ada@example.com \u00B7 Work", first.Subtitle);
        Assert.Equal("contacts.email", first.IconKey);

        var copyAction = core.Activate(queryNo, block.BlockNo, 0, Pick.Primary);
        Assert.Equal(Flash.Core.FlashActionKind.CopyText, copyAction.Kind);
        Assert.Equal("ada@example.com", copyAction.Argument);

        var mailAction = core.Activate(queryNo, block.BlockNo, 0, Pick.Alternate);
        Assert.Equal(Flash.Core.FlashActionKind.OpenUrl, mailAction.Kind);
        Assert.Equal("mailto:ada@example.com", mailAction.Argument);

        var facetimeAction = core.Activate(queryNo, block.BlockNo, 1, Pick.Action3);
        Assert.Equal(Flash.Core.FlashActionKind.OpenUrl, facetimeAction.Kind);
        Assert.Equal("facetime:+15551234567", facetimeAction.Argument);

        core.SetContacts(Array.Empty<ContactRecord>());
        Assert.Throws<FlashException>(() =>
            core.SetContacts([new ContactRecord("BAD", "Ada", "ada@example.com", ContactValueKind.Email)]));
    }
}
