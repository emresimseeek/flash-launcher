using System.Text;
using Flash.Core;
using FlashDecisionKind = Flash.Core.Native.FlashDecisionKind;
using FlashError = Flash.Core.Native.FlashError;
using FlashExpandMode = Flash.Core.Native.FlashExpandMode;
using FlashKeyDecision = Flash.Core.Native.FlashKeyDecision;
using NativeMethods = Flash.Core.Native.NativeMethods;

namespace Flash.Bridge.Tests;

public sealed class SnippetsTests
{
    private const string Mail = "someone@example.com";
    private const ushort SnippetKind = 4;

    private static Core.Core MailCore(string name, CoreEvents events)
    {
        var core = CommandsTests.NewCore(name, events);
        core.AddSnippet("Mail address", "@@mail", Mail);
        return core;
    }

    private static List<KeyDecision> Type(Core.Core core, string text) =>
        text.EnumerateRunes().Select(r => core.KeyTyped(KeyEvent.Character(r))).ToList();

    private static List<KeyDecision> Expansions(Core.Core core, string text) =>
        Type(core, text).Where(d => d.Expand).ToList();

    private static unsafe uint RawKey(Core.Core core, uint kind, uint ch, FlashKeyDecision* decision)
    {
        FlashError* error = null;
        using var lease = core.Acquire();
        var status = NativeMethods.flash_key_typed(lease.Raw, kind, ch, decision, &error);
        NativeMethods.flash_error_free(error);
        return (uint)status;
    }

    [Fact]
    public void ASnippetLivesItsWholeLife()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("snippets-crud", events);
        var first = core.AddSnippet("Mail address", "@@mail", Mail);
        var second = core.AddSnippet("İmza", ";imza", "Saygılarımla,\nAlex");
        core.Flush(TimeSpan.FromSeconds(5));
        Assert.Equal(
            [
                new Snippet(first, "Mail address", "@@mail", Mail, false),
                new Snippet(second, "İmza", ";imza", "Saygılarımla,\nAlex", false),
            ],
            core.GetSnippets());
        core.UpdateSnippet(first, "Mail", "@@mail", Mail);
        Assert.Equal("Mail", core.GetSnippets()[0].Name);
        core.RemoveSnippet(first);
        Assert.Equal([second], core.GetSnippets().Select(s => s.Id));
        Assert.Equal(FlashErrorKind.NotFound, Assert.Throws<FlashException>(() => core.RemoveSnippet(first)).Kind);
        Assert.True(core.AddSnippet("Again", ";again", "x") > second);
    }

    [Fact]
    public void MailExpandsOnItsSixthKey()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-mail", events);
        var decisions = Type(core, "@@mail");
        Assert.All(decisions.Take(5), d => Assert.Equal(default, d));
        Assert.Equal(new KeyDecision(true, 6, Mail, ExpandMode.Type), decisions[5]);
    }

    [Fact]
    public void ConflictingKeywordsAreRefusedAndSuffixesAllowed()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-conflicts", events);
        foreach (var bad in new[] { "@@m", "x@@mailx" })
        {
            Assert.Equal(
                FlashErrorKind.InvalidArgument,
                Assert.Throws<FlashException>(() => core.AddSnippet("Bad", bad, "x")).Kind);
        }
        core.AddSnippet("Team mail", "x@@mail", "team@example.com");
        Assert.Equal([new KeyDecision(true, 7, "team@example.com", ExpandMode.Type)], Expansions(core, "x@@mail"));
        core.KeyTyped(KeyEvent.Other);
        Assert.Equal([new KeyDecision(true, 6, Mail, ExpandMode.Type)], Expansions(core, "y@@mail"));
    }

    [Fact]
    public void CorrectionsAndResets()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-corrections", events);
        Type(core, "@@maxx");
        Assert.Equal(default, core.KeyTyped(KeyEvent.Backspace));
        Assert.Equal(default, core.KeyTyped(KeyEvent.Backspace));
        Assert.Single(Expansions(core, "il"));
        foreach (var reset in new[] { KeyEvent.Other, KeyEvent.Enter })
        {
            core.KeyTyped(KeyEvent.Other);
            Type(core, "@@ma");
            Assert.Equal(default, core.KeyTyped(reset));
            Assert.Empty(Expansions(core, "il"));
        }
    }

    [Fact]
    public void TheModeFollowsBreaksLengthAndTheThreshold()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-modes", events);
        core.AddSnippet("Lines", ";nl", "a\nb");
        core.AddSnippet("Short", ";s99", new string('x', 99));
        core.AddSnippet("Long", ";l100", new string('y', 100));
        ExpandMode Mode(string keyword)
        {
            core.KeyTyped(KeyEvent.Other);
            return Expansions(core, keyword).Single().Mode;
        }
        Assert.Equal(ExpandMode.Paste, Mode(";nl"));
        Assert.Equal(ExpandMode.Type, Mode(";s99"));
        Assert.Equal(ExpandMode.Paste, Mode(";l100"));
        core.SetSetting("snippets.paste_threshold", "200");
        Assert.Equal(ExpandMode.Type, Mode(";l100"));
    }

    [Fact]
    public void TheCoreIgnoresItsOwnEcho()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-echo", events);
        core.AddSnippet("Loop", ";loop", "a;loop");
        Assert.Equal([new KeyDecision(true, 5, "a;loop", ExpandMode.Type)], Expansions(core, ";loop"));
        for (var i = 0; i < 5; i++)
        {
            Assert.Equal(default, core.KeyTyped(KeyEvent.Backspace));
        }
        Assert.Empty(Expansions(core, "a;loop"));
        Assert.Single(Expansions(core, ";loop"));
    }

    [Fact]
    public void RootSearchFindsAndPastesASnippet()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-root", events);
        var (n, rows) = CommandsTests.Rows(core, events, "mail address");
        Assert.Equal(SnippetKind, rows[0].Kind);
        Assert.Equal("Mail address", rows[0].Title);
        Assert.Equal(new FlashAction(FlashActionKind.PasteText, Mail), core.Activate(n.QueryNo, n.BlockNo, 0));
        Assert.Equal(
            new FlashAction(FlashActionKind.CopyText, Mail),
            core.Activate(n.QueryNo, n.BlockNo, 0, Pick.Alternate));
    }

    [Fact]
    public unsafe void BadRawKeysAreInvalidAndResetTheDecision()
    {
        using var events = new CoreEvents();
        using var core = MailCore("snippets-raw", events);
        const uint invalid = (uint)FlashErrorKind.InvalidArgument;
        foreach (var (kind, ch) in new (uint, uint)[] { (0, 0), (5, 0), (1, 0xD800), (2, 65) })
        {
            var decision = new FlashKeyDecision { kind = 9, erase = 9, mode = 9 };
            decision.text.len = 9;
            Assert.Equal(invalid, RawKey(core, kind, ch, &decision));
            Assert.Equal(0u, decision.kind);
            Assert.Equal(0u, (uint)decision.text.len);
        }
        Assert.Equal(invalid, RawKey(core, 1, 'a', null));
    }

    [Fact]
    public unsafe void TheBorrowedTextOutlivesItsSnippetUntilTheNextKey()
    {
        using var events = new CoreEvents();
        using var core = CommandsTests.NewCore("snippets-borrow", events);
        // Paste mode (two lines): no echo holds the text, only the core's pin.
        var id = core.AddSnippet("Two lines", ";two", "line one\nline two");
        FlashKeyDecision decision = default;
        foreach (var c in ";tw")
        {
            Assert.Equal(0u, RawKey(core, 1, c, &decision));
        }
        Assert.Equal(0u, RawKey(core, 1, 'o', &decision));
        Assert.Equal((uint)FlashDecisionKind.Expand, decision.kind);
        Assert.Equal((uint)FlashExpandMode.Paste, decision.mode);
        core.RemoveSnippet(id);
        core.AddSnippet("Other", ";oth", "something else entirely");
        Assert.Equal("line one\nline two", Encoding.UTF8.GetString(decision.text.ptr, (int)decision.text.len));
        FlashKeyDecision next = default;
        Assert.Equal(0u, RawKey(core, 2, 0, &next));
        Assert.Equal((uint)FlashDecisionKind.None, next.kind);
    }

    [Fact]
    public void SnippetTemplatesRenderAndDecodeExpandTemplate()
    {
        byte[] key =
        [
            0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
        ];
        using var dir = new Scratch("cs-snippet-templates");
        using var core = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.SnippetTemplates, RandomKey = key });
        TestHooks.SetClock(core, 4_102_444_800_000);
        core.AddSnippet("Date Note", ";dt", "Ayşe {date}[{cursor}]");

        Assert.Equal(
            [new KeyDecision(true, 3, "Ayşe {date}[{cursor}]", default, IsTemplate: true)],
            Expansions(core, ";dt"));

        var rendered = core.RenderSnippet("Ayşe {date}[{cursor}]");
        Assert.Equal("Ayşe 1 Jan 2100[]", rendered.Text);
        Assert.Equal(Encoding.UTF8.GetByteCount("Ayşe 1 Jan 2100["), rendered.CursorAt);
        Assert.Equal(ExpandMode.Type, rendered.Mode);

        Assert.Throws<FlashException>(() => core.RenderSnippet("{date}", new SnippetRenderRequest(UtcOffsetSeconds: 86_400)));
    }
}
