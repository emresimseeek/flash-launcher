using Flash.Core;
using Flash.Kit.Keys;
using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

/// <summary>A US-like layout: letters and digits, Shift for capitals, AltGr+Q for "@", "'" a dead key.</summary>
internal sealed class FakeKeyText : IKeyText
{
    public nint ImeLayout { get; set; } = 99;

    public int Calls { get; private set; }

    public int Translate(ushort virtualKey, ushort scanCode, ReadOnlySpan<byte> state, Span<char> buffer, nint layout)
    {
        Calls++;
        var shift = (state[Vk.Shift] & 0x80) != 0;
        var caps = (state[Vk.Capital] & 1) != 0;
        var ctrlAlt = (state[Vk.Control] & 0x80) != 0 && (state[Vk.Menu] & 0x80) != 0;
        if (virtualKey == 0xDE)
        {
            buffer[0] = '´';
            return -1;
        }
        if (ctrlAlt)
        {
            if (virtualKey == 'Q')
            {
                buffer[0] = '@';
                return 1;
            }
            return 0;
        }
        if (virtualKey is >= (ushort)'A' and <= (ushort)'Z')
        {
            var upper = shift ^ caps;
            buffer[0] = upper ? (char)virtualKey : char.ToLowerInvariant((char)virtualKey);
            return 1;
        }
        if (virtualKey is >= (ushort)'0' and <= (ushort)'9')
        {
            buffer[0] = (char)virtualKey;
            return 1;
        }
        if (virtualKey == 0xBA)
        {
            buffer[0] = shift ? ':' : ';';
            return 1;
        }
        if (virtualKey == 0x20)
        {
            buffer[0] = ' ';
            return 1;
        }
        if (virtualKey == 0x03)
        {
            // A key whose translation is a control character.
            buffer[0] = '\u0003';
            return 1;
        }
        if (virtualKey == 0x07)
        {
            // A ligature of two scalars, one of them outside the basic plane.
            buffer[0] = 'f';
            buffer[1] = '\uD83D';
            buffer[2] = '\uDE00';
            return 3;
        }
        return 0;
    }

    public bool IsImeLayout(nint layout) => layout == ImeLayout;
}

internal sealed class FakeKeyContext : IKeyContext
{
    public nint Window { get; set; } = 500;
    public nint Layout { get; set; } = 1;
    public HashSet<nint> Flash { get; } = [];
    public long Clock { get; set; } = 1_000_000;

    public nint ForegroundWindow() => Window;

    public nint LayoutOf(nint window) => Layout;

    public bool IsFlashWindow(nint window) => Flash.Contains(window);

    public long Now() => Clock;
}

public sealed class KeysTests
{
    private static RawKey Make(ushort vk, ushort scan = 0, bool extended = false) => new(false, vk, scan, extended, 0, false, 0);

    private static RawKey Break(ushort vk, ushort scan = 0, bool extended = false) => new(true, vk, scan, extended, 0, false, 0);

    private static RawKey Packet(char unit) => new(false, Vk.Packet, 0, false, 0, true, unit);

    private static string Show(IEnumerable<KeyEvent> events) => string.Join(" ", events.Select(e => e.Kind switch
    {
        KeyKind.Char => e.Char.ToString(),
        KeyKind.Backspace => "<bs>",
        KeyKind.Enter => "<enter>",
        _ => "<other>",
    }));

    private static string Map(KeyMapper mapper, params RawKey[] keys)
    {
        var output = new KeyEvent[8];
        var all = new List<KeyEvent>();
        foreach (var key in keys)
        {
            var n = mapper.Map(key, 1, output);
            all.AddRange(output.Take(n));
        }
        return Show(all);
    }

    public static TheoryData<string, RawKey[], string> Rows => new()
    {
        { "letter", [Make('A')], "a" },
        { "shifted letter", [Make(Vk.Shift, 0x2A), Make('A'), Break(Vk.Shift, 0x2A)], "A" },
        { "right shift", [Make(Vk.Shift, Vk.RightShiftScan), Make('B')], "B" },
        { "hook left shift", [Make(Vk.LeftShift), Make('B')], "B" },
        { "ctrl letter", [Make(Vk.Control), Make('C')], "<other>" },
        { "win letter", [Make(Vk.LeftWin), Make('D')], "<other>" },
        { "alt letter", [Make(Vk.Menu), Make('E')], "<other>" },
        { "backspace", [Make(Vk.Back)], "<bs>" },
        { "enter", [Make(Vk.Return)], "<enter>" },
        { "keypad enter", [Make(Vk.Return, 0x1C, extended: true)], "<enter>" },
        { "tab", [Make(Vk.Tab)], "<other>" },
        { "escape", [Make(Vk.Escape)], "<other>" },
        { "arrow", [Make(0x25)], "<other>" },
        { "home", [Make(0x24)], "<other>" },
        { "page down", [Make(0x22)], "<other>" },
        { "delete", [Make(Vk.Delete)], "<other>" },
        { "insert", [Make(Vk.Insert)], "<other>" },
        { "f1", [Make(Vk.F1)], "<other>" },
        { "f24", [Make(Vk.F24)], "<other>" },
        { "ime process key", [Make(Vk.ProcessKey)], "<other>" },
        { "modifiers alone", [Make(Vk.Shift, 0x2A), Make(Vk.Control), Make(Vk.Menu), Make(Vk.LeftWin), Make(Vk.Capital)], "" },
        { "break", [Break('A')], "" },
        { "packet", [Packet('é')], "é" },
        { "control translation", [Make(0x03)], "<other>" },
        { "no translation", [Make(0xFF)], "<other>" },
        { "ligature", [Make(0x07)], "f 😀" },
        { "autorepeat", [Make('A'), Make('A')], "a a" },
        { "caps lock", [Make(Vk.Capital), Break(Vk.Capital), Make('A')], "A" },
        { "keypad digit with alt", [Make(Vk.Menu), Make(Vk.Numpad0 + 2)], "<other>" },
    };

    [Theory]
    [MemberData(nameof(Rows))]
    public void MapperCoversEveryRowOfTheTable(string row, RawKey[] keys, string expected)
    {
        Assert.NotNull(row);
        Assert.Equal(expected, Map(new KeyMapper(new FakeKeyText()), keys));
    }

    [Theory]
    [InlineData(0x04090409L, false)]
    [InlineData(0x041F041FL, false)]
    [InlineData(0xF0020409L, false)]
    [InlineData(0x04110411L, true)]
    [InlineData(0x04120412L, true)]
    [InlineData(0x08040804L, true)]
    [InlineData(0x04040404L, true)]
    [InlineData(0x042A042AL, true)]
    [InlineData(0x045E045EL, true)]
    [InlineData(0x04730473L, true)]
    [InlineData(0x04780478L, true)]
    [InlineData(0x04190419L, false)]
    [InlineData(0xE0010411L, true)]
    [InlineData(unchecked((long)0xFFFFFFFFE0200409UL), true)]
    public void ImeLayoutsAreTheInputMethodLanguagesAndLegacyImes(long layout, bool ime) =>
        Assert.Equal(ime, InputLayouts.IsImeLayout((nint)layout));

    [Fact]
    public void DeadKeyMapsToOther()
    {
        var mapper = new KeyMapper(new FakeKeyText());
        Assert.Equal("<other> e", Map(mapper, Make(0xDE), Make('E')));
    }

    [Fact]
    public void DeadKeyLayoutRuleStopsTheLayout()
    {
        var mapper = new KeyMapper(new FakeKeyText()) { DeadKeyLayoutRule = true };
        Assert.Equal("<other> <other>", Map(mapper, Make(0xDE), Make('E')));
    }

    [Fact]
    public void AltGrKeepsCharacters()
    {
        var mapper = new KeyMapper(new FakeKeyText());
        // AltGr arrives as the left Ctrl the layout adds and the right Alt.
        Assert.Equal("@", Map(mapper, Make(Vk.Control, 0x1D), Make(Vk.Menu, 0x38, extended: true), Make('Q')));
    }

    [Fact]
    public void AltWithoutCtrlIsOther()
    {
        var mapper = new KeyMapper(new FakeKeyText());
        Assert.Equal("<other>", Map(mapper, Make(Vk.Menu, 0x38), Make('Q')));
        Assert.Equal("<other>", Map(new KeyMapper(new FakeKeyText()), Make(Vk.Menu, 0x38, extended: true), Make('Q')));
    }

    [Fact]
    public void SurrogatePairsJoinAndLoneSurrogateIsOther()
    {
        var mapper = new KeyMapper(new FakeKeyText());
        Assert.Equal("😀", Map(mapper, Packet('\uD83D'), Packet('\uDE00')));
        Assert.Equal("<other> a", Map(mapper, Packet('\uD83D'), Make('A')));
        Assert.Equal("<other>", Map(mapper, Packet('\uDE00')));
        Assert.Equal("<other> x", Map(mapper, Packet('\uD83D'), Packet('x')));
    }

    [Fact]
    public void EachKeyIsTranslatedOncePerLayoutAndModifierState()
    {
        var text = new FakeKeyText();
        var mapper = new KeyMapper(text);
        Assert.Equal("a a a", Map(mapper, Make('A'), Make('A'), Make('A')));
        Assert.Equal(1, text.Calls);
        // Shift is another state, so another translation; the plain key is still known afterwards.
        Assert.Equal("A a", Map(mapper, Make(Vk.Shift, 0x2A), Make('A'), Break(Vk.Shift, 0x2A), Make('A')));
        Assert.Equal(2, text.Calls);
        // A dead key's answer is kept too, and still maps to other.
        Assert.Equal("<other> <other>", Map(mapper, Make(0xDE), Make(0xDE)));
        Assert.Equal(3, text.Calls);
        // Another layout translates again.
        var output = new KeyEvent[8];
        Assert.Equal(1, mapper.Map(Make('A'), 2, output));
        Assert.Equal(4, text.Calls);
    }

    [Fact]
    public void NumpadWithAltIsOtherWithoutToUnicodeEx()
    {
        var text = new FakeKeyText();
        var mapper = new KeyMapper(text);
        Assert.Equal("<other> <other>", Map(mapper, Make(Vk.Menu, 0x38), Make(Vk.Numpad0, 0x52), Make(0x21, 0x49), Break(Vk.Menu, 0x38)));
        Assert.Equal(0, text.Calls);
        Assert.Equal(0, mapper.Translations);
        // AltGr too: a numpad key with either Alt down never reaches the translation.
        Assert.Equal("<other>", Map(mapper, Make(Vk.Control, 0x1D), Make(Vk.Menu, 0x38, extended: true), Make(Vk.Numpad0 + 5, 0x4C)));
        Assert.Equal(0, text.Calls);
    }

    [Fact]
    public void ImeLayoutMapsEveryKeyToOther()
    {
        var text = new FakeKeyText { ImeLayout = 1 };
        Assert.Equal("<other> <other> <other> <other>", Map(new KeyMapper(text), Make('A'), Make('1'), Make(Vk.Back), Make(Vk.Return)));
        Assert.Equal(0, text.Calls);
    }

    private sealed class Pipeline
    {
        public List<KeyEvent> Typed { get; } = [];
        public List<int> Threads { get; } = [];
        public List<ExpansionRequest> Expansions { get; } = [];
        public FakeKeyContext Context { get; } = new();
        public KeyLane Lane { get; }
        public SnippetWatcher Watcher { get; }
        public Func<KeyEvent, KeyDecision> Decide { get; set; } = _ => default;

        public Pipeline()
        {
            Lane = new KeyLane(() => Context.Clock, 1_000_000);
            Watcher = new SnippetWatcher(k =>
            {
                Typed.Add(k);
                Threads.Add(Environment.CurrentManagedThreadId);
                return Decide(k);
            }, new KeyMapper(new FakeKeyText()), Lane, Context, Expansions.Add);
        }

        public string Seen => Show(Typed);
    }

    [Fact]
    public void FirstEventAfterStartSendsOther()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(Make('A'));
        p.Watcher.OnKey(Make('B'));
        Assert.Equal("<other> a b", p.Seen);
    }

    [Fact]
    public void ForegroundChangeSendsOneOther()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(Make('A'));
        p.Context.Window = 501;
        p.Watcher.OnKey(Make('B'));
        p.Watcher.OnKey(Make('C'));
        Assert.Equal("<other> a <other> b c", p.Seen);
    }

    [Fact]
    public void LayoutIsReadOnAWindowChangeAndAgainAfterTheRefresh()
    {
        var p = new Pipeline();
        p.Watcher.LayoutRefresh = 500;
        p.Watcher.OnKey(Make('A'));
        // A switch to an input method's layout in the same window: the layout read before is kept...
        p.Context.Layout = 99;
        p.Watcher.OnKey(Make('B'));
        Assert.Equal("<other> a b", p.Seen);
        // ...until the refresh comes round.
        p.Context.Clock += 500;
        p.Watcher.OnKey(Make('C'));
        Assert.Equal("<other> a b <other>", p.Seen);
        // A new window reads its layout at once.
        p.Context.Layout = 1;
        p.Context.Window = 502;
        p.Watcher.OnKey(Make('D'));
        Assert.Equal("<other> a b <other> <other> d", p.Seen);
    }

    [Fact]
    public void ExpansionIsDroppedWhenTheLayoutChangedInsideTheWindow()
    {
        var p = new Pipeline { Decide = k => k.Kind == KeyKind.Char && k.Char.Value == '1' ? new KeyDecision(true, 4, "x", ExpandMode.Paste) : default };
        p.Watcher.LayoutRefresh = 500;
        p.Watcher.OnKey(Make('A'));
        // A switch to an input method's layout before the refresh: the keyword's keys were mapped on
        // the old layout, so nothing may be injected.
        p.Context.Layout = 99;
        p.Watcher.OnKey(Make('1'));
        Assert.Empty(p.Expansions);
        Assert.Null(p.Lane.Pending);
        Assert.Equal(1, p.Watcher.DroppedForLayout);
        Assert.Equal("<other> a 1 <other>", p.Seen);
        // The layout read for the check is used from the next key on.
        p.Watcher.OnKey(Make('B'));
        Assert.Equal("<other> a 1 <other> <other>", p.Seen);
    }

    [Fact]
    public void ExpansionOnAnUnchangedLayoutGoesAhead()
    {
        var p = new Pipeline { Decide = k => k.Kind == KeyKind.Char && k.Char.Value == '1' ? new KeyDecision(true, 4, "x", ExpandMode.Paste) : default };
        p.Watcher.LayoutRefresh = 500;
        p.Watcher.OnKey(Make('A'));
        p.Watcher.OnKey(Make('1'));
        _ = Assert.Single(p.Expansions);
        Assert.Equal(0, p.Watcher.DroppedForLayout);
    }

    [Fact]
    public void ReleasesSendNothing()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(Make('A'));
        p.Context.Window = 503;
        p.Watcher.OnKey(Break('A'));
        Assert.Equal("<other> a", p.Seen);
        p.Watcher.OnKey(Make('B'));
        Assert.Equal("<other> a <other> b", p.Seen);
    }

    [Fact]
    public void GenerationBumpSendsOneOtherLazily()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(Make('A'));
        p.Lane.BumpGeneration();
        p.Lane.BumpGeneration();
        Assert.Equal("<other> a", p.Seen);
        p.Watcher.OnKey(Make('B'));
        Assert.Equal("<other> a <other> b", p.Seen);
    }

    [Fact]
    public void TaggedEventsAreDroppedBeforeTheCore()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(Make('A'));
        p.Watcher.OnKey(new RawKey(false, Vk.Back, 0x0E, false, InputTag.Value, true, 0));
        p.Watcher.OnKey(new RawKey(true, Vk.Back, 0x0E, false, InputTag.Value, true, 0));
        Assert.Equal("<other> a", p.Seen);
        Assert.Equal((2, 0), p.Lane.Dropped);
    }

    [Fact]
    public void TagIsComparedAsThirtyTwoBits()
    {
        var wide = unchecked((nuint)0xFFFF_FFFF_0000_0000UL | InputTag.Value);
        Assert.Equal(InputTag.Value, KeyFacts.Tag(wide));
        var p = new Pipeline();
        p.Watcher.OnKey(new RawKey(false, 'A', 0x1E, false, KeyFacts.Tag(wide), false, 0));
        Assert.Empty(p.Typed);
    }

    [Fact]
    public void RawInputCodeIsMaskedFromWParam()
    {
        Assert.Equal(1u, KeyFacts.RawInputCode(0x0101));
        Assert.Equal(0u, KeyFacts.RawInputCode(0x1200));
    }

    [Fact]
    public void InjectionWindowDropsOnlyDuringAndFiftyMsAfter()
    {
        var p = new Pipeline();
        var synthetic = new RawKey(false, 'A', 0x1E, false, 0, true, 0);
        p.Lane.InjectionStarted();
        p.Watcher.OnKey(synthetic);
        p.Lane.InjectionEnded();
        p.Context.Clock += 50_000;
        p.Watcher.OnKey(synthetic);
        Assert.Empty(p.Typed);
        Assert.Equal((0, 2), p.Lane.Dropped);
        p.Context.Clock += 1_000;
        p.Watcher.OnKey(synthetic);
        Assert.Equal("<other> a", p.Seen);
    }

    [Fact]
    public void InjectionWindowIsOffOnceTheTagArrives()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(new RawKey(false, Vk.Back, 0x0E, false, InputTag.Value, true, 0));
        p.Lane.InjectionStarted();
        p.Watcher.OnKey(new RawKey(false, 'A', 0x1E, false, 0, true, 0));
        Assert.Equal("<other> a", p.Seen);
    }

    [Fact]
    public void CapsLockIgnoresItsRepeats()
    {
        var mapper = new KeyMapper(new FakeKeyText());
        Assert.Equal("A", Map(mapper, Make(Vk.Capital), Make(Vk.Capital), Make(Vk.Capital), Break(Vk.Capital), Make('A')));
    }

    [Fact]
    public void UntaggedInjectedEventsAreKept()
    {
        var p = new Pipeline();
        p.Watcher.OnKey(new RawKey(false, 'A', 0x1E, false, 0, true, 0));
        p.Watcher.OnKey(Packet('b'));
        Assert.Equal("<other> a b", p.Seen);
        // A hardware key during Flash's own injection is the user's and is kept.
        p.Lane.InjectionStarted();
        p.Watcher.OnKey(Make('C'));
        Assert.EndsWith("c", p.Seen, StringComparison.Ordinal);
    }

    [Fact]
    public void KeyTypedRunsOnlyOnTheKeyThread()
    {
        var p = new Pipeline();
        var keyThread = new Thread(() =>
        {
            p.Watcher.OnKey(Make('A'));
            p.Watcher.OnKey(Make('B'));
        });
        keyThread.Start();
        keyThread.Join();
        Assert.All(p.Threads, t => Assert.Equal(keyThread.ManagedThreadId, t));
    }

    [Fact]
    public void FlashWindowMapsToOther()
    {
        var p = new Pipeline();
        p.Context.Flash.Add(500);
        p.Watcher.OnKey(Make('A'));
        Assert.Equal("<other> <other>", p.Seen);
    }

    [Fact]
    public void MatchModeKeepsCountsOnly()
    {
        var p = new Pipeline { };
        p.Watcher.Match = new KeyMatch("ab");
        p.Watcher.OnKey(Make('A'));
        p.Watcher.OnKey(Make('C'));
        Assert.Equal(1, p.Watcher.Match.Matched);
        Assert.Equal(1, p.Watcher.Match.Differed);
    }

    [Fact]
    public void ExpandDecisionGoesToTheClipboardThreadWithTheWindow()
    {
        var p = new Pipeline { Decide = k => k.Kind == KeyKind.Char && k.Char.Value == '1' ? new KeyDecision(true, 4, "flash snippet", ExpandMode.Type) : default };
        p.Watcher.OnKey(Make('1'));
        var request = Assert.Single(p.Expansions);
        Assert.Equal(4, request.Erase);
        Assert.Equal(500, request.Window);
        Assert.Same(request.Ticket, p.Lane.Pending);
    }

    [Fact]
    public void ForeignKeyBeforeTheJobCancels()
    {
        var p = new Pipeline { Decide = k => k.Kind == KeyKind.Char && k.Char.Value == '1' ? new KeyDecision(true, 4, "x", ExpandMode.Paste) : default };
        p.Watcher.OnKey(Make('1'));
        p.Watcher.OnKey(Break('1'));
        var ticket = p.Expansions[0].Ticket;
        Assert.False(ticket.IsCancelled);
        p.Watcher.OnKey(Make('X'));
        Assert.True(ticket.IsCancelled);
        Assert.False(ticket.TryStartInjecting());
    }

    [Fact]
    public void MouseDownBeforeTheJobCancels()
    {
        var p = new Pipeline { Decide = k => k.Kind == KeyKind.Char && k.Char.Value == '1' ? new KeyDecision(true, 4, "x", ExpandMode.Paste) : default };
        p.Watcher.OnKey(Make('1'));
        var generation = p.Lane.Generation;
        p.Watcher.OnMouseDown();
        Assert.True(p.Expansions[0].Ticket.IsCancelled);
        Assert.NotEqual(generation, p.Lane.Generation);
    }

    [Fact]
    public void InjectionStartedFirstIsNotCancelled()
    {
        var ticket = new ExpansionTicket();
        Assert.True(ticket.TryStartInjecting());
        Assert.False(ticket.TryCancel());
    }

    private sealed class FakeControl : IKeyWatcherControl
    {
        public List<string> Calls { get; } = [];

        public void Start() => Calls.Add("start");

        public void Stop() => Calls.Add("stop");
    }

    private static Snippet Snip(bool disabled = false) => new(1, "n", ";k", "t", disabled);

    [Fact]
    public void WatcherRunsOnlyWithAnExpandableSnippet()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: false);
        gate.SnippetsRead([]);
        gate.SnippetsRead([Snip(disabled: true)]);
        Assert.Empty(control.Calls);
        gate.SnippetsRead([Snip(disabled: true), Snip()]);
        Assert.Equal(["start"], control.Calls);
        Assert.True(gate.Running);
    }

    [Fact]
    public void RemovingTheLastSnippetStopsTheWatcherAndItsThread()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: false);
        gate.SnippetsRead([Snip()]);
        gate.SnippetsRead([]);
        Assert.Equal(["start", "stop"], control.Calls);
        Assert.False(gate.Running);
    }

    [Fact]
    public void WatchersOffStartsNothing()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: true);
        gate.SnippetsRead([Snip()]);
        gate.Locked(false);
        Assert.Empty(control.Calls);
    }

    [Fact]
    public void LockStopsTheWatcherAndUnlockRestartsIt()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: false);
        gate.SnippetsRead([Snip()]);
        gate.Locked(true);
        gate.Locked(false);
        gate.Shutdown();
        Assert.Equal(["start", "stop", "start", "stop"], control.Calls);
    }

    [Fact]
    public void ExpandOffStopsTheWatcherWithSnippetsLeft()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: false);
        gate.SnippetsRead([Snip()], expandOn: true);
        gate.SnippetsRead([Snip()], expandOn: false);
        Assert.False(gate.Running);
        gate.Locked(true);
        gate.Locked(false);
        Assert.False(gate.Running);
        gate.SnippetsRead([Snip()], expandOn: true);
        Assert.Equal(["start", "stop", "start"], control.Calls);
    }

    [Fact]
    public void ResumeWhileLockedWaitsForTheUnlock()
    {
        var control = new FakeControl();
        var gate = new WatcherGate(control, watchersOff: false);
        gate.SnippetsRead([Snip()]);
        gate.Locked(true);
        gate.Suspended(true);
        gate.Suspended(false);
        Assert.False(gate.Running);
        gate.Locked(false);
        Assert.True(gate.Running);
        Assert.Equal(["start", "stop", "start"], control.Calls);
    }

    [Fact]
    public void RegistrationIsVerifiedAfterEachWindowShows()
    {
        Assert.True(KeyFacts.RegistrationHolds([(1, 6, 7), (1, 2, 7)], 7, mouse: true));
        Assert.False(KeyFacts.RegistrationHolds([(1, 6, 8), (1, 2, 7)], 7, mouse: true));
        Assert.False(KeyFacts.RegistrationHolds([(1, 6, 7)], 7, mouse: true));
        Assert.True(KeyFacts.RegistrationHolds([(1, 6, 7)], 7, mouse: false));
    }

    [Fact]
    public void StopRemovesOnlyTheKeyThreadsOwnClasses()
    {
        Assert.Equal([(ushort)6, (ushort)2], KeyFacts.UsagesToRemove([(1, 6, 7), (1, 2, 7)], 7, mouse: true));
        // Another window took the keyboard: only the mouse, still the key thread's, is removed.
        Assert.Equal([(ushort)2], KeyFacts.UsagesToRemove([(1, 6, 8), (1, 2, 7)], 7, mouse: true));
        Assert.Empty(KeyFacts.UsagesToRemove([(1, 6, 8)], 7, mouse: false));
        Assert.Equal([(ushort)6], KeyFacts.UsagesToRemove([(1, 6, 7), (1, 2, 7)], 7, mouse: false));
    }

    [Fact]
    public void HookSourceQueuesAndReturnsAtOnce()
    {
        var wakes = 0;
        var relay = new KeyRelay(() => wakes++);
        var delivered = new List<RawKey>();
        relay.Enqueue(Make('A'));
        relay.Enqueue(Break('A'));
        Assert.Equal(2, wakes);
        Assert.Empty(delivered);
        Assert.Equal(2, relay.Drain(delivered.Add));
        Assert.Equal(2, delivered.Count);
    }

    [Fact]
    public void HookIsReinstalledOnUnlockResumeAndActivation()
    {
        var installs = 0;
        var keeper = new HookReinstaller(() => installs++);
        keeper.Unlocked();
        keeper.Resumed();
        keeper.FlashActivated();
        Assert.Equal(3, installs);
    }
}

public sealed class ExpansionTests
{
    private readonly ClockedTimers _clock = new();
    private readonly FakeClipboard _io = new();
    private readonly FakeInjector _input;
    private readonly FakeFront _front;
    private readonly KeyLane _lane;
    private readonly FakeChecks _checks = new();
    private readonly FakePassword _password = new();
    private readonly List<string?> _status = [];
    private readonly List<string> _lines = [];
    private readonly ExpansionPerformer _performer;
    private readonly PasteService _paste;

    internal sealed class FakeChecks : IExpansionChecks
    {
        public nint Window { get; set; } = 500;
        public TargetIntegrity Level { get; set; } = TargetIntegrity.Medium;

        public nint ForegroundWindow() => Window;

        public bool IsFlashWindow(nint window) => window == 900;

        public TargetIntegrity Integrity() => Level;
    }

    internal sealed class FakePassword : IPasswordFieldProbe
    {
        public bool? Answer { get; set; } = false;
        public bool Silent { get; set; }
        public int Asked { get; private set; }

        public void Ask(Action<bool?> answer)
        {
            Asked++;
            if (!Silent)
            {
                answer(Answer);
            }
        }
    }

    public ExpansionTests()
    {
        _input = new FakeInjector(_clock);
        _front = new FakeFront(_clock) { AppAt = TimeSpan.Zero };
        _lane = new KeyLane(() => _clock.Now.Ticks, TimeSpan.TicksPerSecond);
        _paste = new PasteService(_io, new LaneInjector(_input, _lane), _front, _clock, () => _clock.Now, () => { }, _ => { });
        _performer = new ExpansionPerformer(_paste, _lane, _checks, _password, _clock, _status.Add, _lines.Add);
    }

    private ExpansionRequest Request(int erase = 3, string text = "flash snippet") => new(erase, text, 500, new ExpansionTicket(), 1);

    private List<KeyStroke> AllSent => _input.Sent.SelectMany(s => s.Strokes).ToList();

    [Fact]
    public void ExpansionAlwaysPastesWhateverTheMode()
    {
        _io.UserCopies("mine");
        _performer.Enqueue(Request());
        _clock.AdvanceMs(10);
        Assert.Equal(2, _input.Sent.Count);
        Assert.Equal([new(VirtualKeys.Control, false), new(VirtualKeys.V, false), new(VirtualKeys.V, true), new(VirtualKeys.Control, true)], _input.Sent[1].Strokes);
        Assert.Equal("flash snippet", _io.Text());
        _clock.AdvanceMs(400);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void EraseCountMatchesTheDecision()
    {
        _performer.Enqueue(Request(erase: 4));
        _clock.AdvanceMs(10);
        var erase = _input.Sent[0].Strokes;
        Assert.Equal(8, erase.Count);
        Assert.All(erase, s => Assert.Equal(VirtualKeys.Back, s.VirtualKey));
        Assert.Equal([false, true, false, true, false, true, false, true], erase.Select(s => s.Up));
    }

    [Fact]
    public void UnsavableClipboardKeepsTheKeyword()
    {
        _io.UserCopies("x", (StandardFormats.EnhMetafile, [1]));
        _performer.Enqueue(Request());
        _clock.AdvanceMs(500);
        Assert.Empty(_input.Sent);
        Assert.Equal("x", _io.Text());
        Assert.Contains(PasteService.ExpandBusyText, _status);
    }

    [Fact]
    public void HeldShiftIsAwaitedBeforeTheErase()
    {
        _input.Held.Add(VirtualKeys.Shift);
        _input.ReleaseAt = TimeSpan.FromMilliseconds(40);
        _performer.Enqueue(Request());
        _clock.AdvanceMs(30);
        Assert.Empty(_input.Sent);
        _clock.AdvanceMs(20);
        Assert.Equal(TimeSpan.FromMilliseconds(40), _input.Sent[0].At);
        Assert.DoesNotContain(new KeyStroke(VirtualKeys.Shift, true), _input.Sent[0].Strokes);
    }

    [Fact]
    public void PasswordFieldOrProbeFailureNeverExpands()
    {
        _password.Answer = true;
        _performer.Enqueue(Request());
        _password.Answer = null;
        _performer.Enqueue(Request());
        _clock.AdvanceMs(500);
        Assert.Empty(_input.Sent);
        Assert.Equal(2, _performer.PasswordDrops);
        Assert.All(_lines, l => Assert.EndsWith("dropped=password", l, StringComparison.Ordinal));
    }

    [Fact]
    public void UiaTimeoutNeverExpands()
    {
        _password.Silent = true;
        _performer.Enqueue(Request());
        _clock.AdvanceMs(149);
        Assert.Empty(_lines);
        _clock.AdvanceMs(1);
        Assert.Empty(_input.Sent);
        Assert.Equal(1, _performer.PasswordDrops);
    }

    [Fact]
    public void ElevatedTargetNeverExpands()
    {
        _checks.Level = TargetIntegrity.Elevated;
        _performer.Enqueue(Request());
        _clock.AdvanceMs(500);
        Assert.Empty(_input.Sent);
        Assert.Equal(0, _password.Asked);
        Assert.Contains(ExpansionPerformer.ElevatedText, _status);
    }

    [Fact]
    public void ForegroundChangeBeforeTheJobCancels()
    {
        _checks.Window = 501;
        _performer.Enqueue(Request());
        _clock.AdvanceMs(500);
        Assert.Empty(_input.Sent);
        Assert.Equal(1, _performer.Cancelled);
        Assert.Contains("cancelled=1", _lines.Single());
    }

    [Fact]
    public void CancelledTicketSendsNothingAndGivesTheClipboardBack()
    {
        _io.UserCopies("mine");
        _input.Held.Add(VirtualKeys.Shift);
        _input.ReleaseAt = TimeSpan.FromMilliseconds(40);
        var request = Request();
        _performer.Enqueue(request);
        _clock.AdvanceMs(20);
        Assert.True(request.Ticket.TryCancel());
        _clock.AdvanceMs(100);
        Assert.Empty(_input.Sent);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void QuitDropsAnUnstartedJob()
    {
        _lane.Quitting = true;
        _performer.Enqueue(Request());
        _clock.AdvanceMs(500);
        Assert.Empty(_input.Sent);
        Assert.EndsWith("dropped=quitting", _lines.Single(), StringComparison.Ordinal);
    }

    [Fact]
    public void SecondExpansionQueuesBehindTheFirst()
    {
        _password.Silent = true;
        _performer.Enqueue(Request(erase: 1));
        _performer.Enqueue(Request(erase: 2));
        Assert.Equal(1, _password.Asked);
        _clock.AdvanceMs(150);
        Assert.Equal(2, _password.Asked);
    }

    [Fact]
    public void ShortSendInputCountStopsTheExpansion()
    {
        _input.InsertLimit = 3;
        _performer.Enqueue(Request(erase: 3));
        _clock.AdvanceMs(10);
        Assert.Single(_input.Sent);
        Assert.Equal("flash snippet", _io.Text());
        _clock.AdvanceMs(400);
        Assert.NotEqual("flash snippet", _io.Text());
    }

    [Fact]
    public void ExpansionEndBumpsTheGenerationAndTheLineCountsOwnEvents()
    {
        var generation = _lane.Generation;
        _performer.Enqueue(Request(erase: 2));
        _clock.AdvanceMs(5);
        Assert.NotEqual(generation, _lane.Generation);
        // The key thread sees Flash's 2 x 2 erase events and the 4-event Ctrl+V by their tag.
        for (var i = 0; i < 8; i++)
        {
            _lane.CountDropped(byTag: true);
        }
        _clock.AdvanceMs(100);
        var line = _lines.Single();
        Assert.Matches(@"^expand erase=2 scalars=13 t_key=1 t_job=\d+ t_erase=\d+ t_ctrlv=\d+ own_dropped=8 by=tag cancelled=0 dropped=-$", line);
    }

    [Fact]
    public void QuitDrainsTheExpansionBeforeFlushingTheRestore()
    {
        // The key watcher stops before the clipboard thread drains; the drained expansion's restore is
        // then flushed at once, so the user's clipboard never keeps the snippet's text.
        var quit = new Flash.Kit.Tests.LifecycleTests.RecordingQuit();
        _ = Flash.Kit.App.Shutdown.Run(quit);
        Assert.True(quit.Calls.IndexOf("StopKeyWatcher") < quit.Calls.IndexOf("StopClipboard"));
        _io.UserCopies("mine");
        _performer.Enqueue(Request());
        _clock.AdvanceMs(5);
        Assert.Equal("flash snippet", _io.Text());
        _paste.FlushPendingRestore();
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void NothingTypedIsLogged()
    {
        _performer.Enqueue(Request(text: "flsecret text"));
        _clock.AdvanceMs(500);
        Assert.All(_lines, l => Assert.DoesNotContain("flsecret", l, StringComparison.Ordinal));
    }
}
