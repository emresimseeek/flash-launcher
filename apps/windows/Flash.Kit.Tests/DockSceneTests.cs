using Flash.Design;
using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The dock's fixed frame, live layout, hit testing and frame-stepping maths.</summary>
public sealed class DockSceneTests
{
    private static readonly ShellRect _area = new(0, 0, 1920, 1040);
    private static readonly DockSettings _on = DockSettings.Default with { Enabled = true };

    private static DockFrame Frame(DockSettings? settings = null, int icons = 5, int dividers = 1, double scale = 1.0) =>
        DockFrames.Place(_area, scale, settings ?? _on, icons, dividers, 0);

    // ---- the frame ----

    [Fact]
    public void TheBottomFrameSitsOnTheEdgeAroundTheRestingPillWithHeadroomAbove()
    {
        var frame = Frame();
        var geometry = DockLayout.Place(_area, 1.0, _on, 5, 1, 0);
        Assert.Equal(geometry.Shown, frame.Shown);
        Assert.Equal(_area.Bottom, frame.Window.Bottom);
        Assert.True(frame.Window.Y < frame.Shown.Y);
        Assert.True(frame.Window.X <= frame.Shown.X && frame.Window.Right >= frame.Shown.Right);
        var grow = (int)Math.Ceiling(frame.IconPx * _on.Magnification);
        Assert.Equal(frame.Margin + frame.Thickness + DockFrames.Headroom(1.0, grow, vertical: false), frame.Window.Height);
        Assert.Equal(frame.Shown.X + (frame.Shown.Width / 2.0) - frame.Window.X, frame.PillCenter);
    }

    [Fact]
    public void TheHeadroomHoldsTheGrownIconTheBounceAndTheNamePill()
    {
        var grow = 29;
        var head = DockFrames.Headroom(1.0, grow, vertical: false);
        Assert.Equal(grow + FlashTokens.Dock.BounceHeight + (2 * FlashTokens.Dock.TooltipGap) + FlashTokens.Dock.TooltipHeight, head);
        Assert.Equal(grow + FlashTokens.Dock.BounceHeight + (2 * FlashTokens.Dock.TooltipGap) + FlashTokens.Dock.TooltipMaxWidth,
            DockFrames.Headroom(1.0, grow, vertical: true));
        Assert.Equal(2 * DockFrames.Headroom(1.0, 0, false), DockFrames.Headroom(2.0, 0, false));
    }

    [Theory]
    [InlineData(DockEdge.Left)]
    [InlineData(DockEdge.Right)]
    public void ASideFrameHugsItsEdgeAndRunsDown(DockEdge edge)
    {
        var frame = Frame(_on with { Edge = edge });
        Assert.True(frame.Vertical);
        Assert.Equal(edge == DockEdge.Left ? _area.X : _area.Right - frame.Window.Width, frame.Window.X);
        Assert.Equal(frame.AcrossLength, frame.Window.Width);
        Assert.True(frame.Window.Y <= frame.Shown.Y && frame.Window.Bottom >= frame.Shown.Bottom);
    }

    [Fact]
    public void AFrameNeverLeavesTheArea()
    {
        var many = Frame(icons: 60, dividers: 2);
        Assert.True(many.Window.X >= _area.X && many.Window.Right <= _area.Right);
        var small = DockFrames.Place(new ShellRect(100, 0, 300, 800), 1.0, _on, 3, 0, 0);
        Assert.True(small.Window.X >= 100 && small.Window.Right <= 400);
    }

    [Fact]
    public void MagnificationOffNeedsNoGrowthRoom()
    {
        var off = Frame(_on with { Magnify = false });
        var on = Frame();
        Assert.True(off.Window.Height < on.Window.Height);
        Assert.True(off.Window.Width < on.Window.Width);
    }

    [Fact]
    public void EdgeLocalAndWindowLocalPointsRoundTrip()
    {
        foreach (var edge in new[] { DockEdge.Bottom, DockEdge.Left, DockEdge.Right })
        {
            var frame = Frame(_on with { Edge = edge });
            var r = frame.ToWindow(10, 30, 0, 5);
            var (along, across) = frame.ToLocal(r.X + 1, r.Y + 1);
            Assert.InRange(along, 10, 30);
            Assert.InRange(across, 0, 5);
            Assert.True(r.X >= 0 && r.Y >= 0 && r.Right <= frame.Window.Width && r.Bottom <= frame.Window.Height);
        }
    }

    // ---- the live layout ----

    [Fact]
    public void AtRestThePillMatchesTheRestingLengthAndIsCentred()
    {
        var frame = Frame();
        var dividers = new[] { false, false, false, true, false, false };
        var scene = DockFrames.Layout(frame, dividers, Ones(5), Zeros(5), (int)_on.Spacing, 1);
        Assert.Equal(DockLayout.Length(5, 1, frame.IconPx, _on, 1.0), scene.PillLength, 6);
        Assert.Equal(frame.PillCenter, scene.PillStart + (scene.PillLength / 2), 6);
        Assert.Equal(6, scene.Slots.Count);
        Assert.True(scene.Slots[3].Divider);
        Assert.Equal(1, scene.Slots[3].Size);
        Assert.All(scene.Slots, s => Assert.Equal(frame.IconBase, s.Base));
    }

    [Fact]
    public void MagnifiedIconsWidenThePillAlongTheDockOnlyAndGrowInward()
    {
        var frame = Frame();
        var dividers = new bool[5];
        var rest = DockFrames.Layout(frame, dividers, Ones(5), Zeros(5), 6, 1);
        var scales = new[] { 1.0, 1.3, 1.6, 1.3, 1.0 };
        var grown = DockFrames.Layout(frame, dividers, scales, Zeros(5), 6, 1);
        Assert.Equal(rest.PillLength + (frame.IconPx * 1.2), grown.PillLength, 6);
        Assert.Equal(frame.PillCenter, grown.PillStart + (grown.PillLength / 2), 6);
        // The near side stays on the pill's padding; the extra size reaches into the headroom.
        Assert.Equal(frame.IconBase, grown.Slots[2].Base);
        Assert.Equal(frame.IconBase + (frame.IconPx * 1.6), grown.Slots[2].Top, 6);
        Assert.True(grown.Slots[2].Top <= frame.AcrossLength);
        // Neighbours never overlap.
        for (var i = 1; i < grown.Slots.Count; i++)
        {
            Assert.True(grown.Slots[i].Center - (grown.Slots[i].Size / 2) >= grown.Slots[i - 1].Center + (grown.Slots[i - 1].Size / 2));
        }
    }

    [Fact]
    public void TheTallestBounceOnTheBiggestIconStillFitsWithItsNamePill()
    {
        var frame = Frame();
        var scene = DockFrames.Layout(frame, new bool[1], [1 + _on.Magnification], [FlashTokens.Dock.BounceHeight], 6, 1);
        var (_, _, _, across1) = DockFrames.TooltipSpan(frame, scene.Slots[0], 120, FlashTokens.Dock.TooltipHeight, FlashTokens.Dock.TooltipGap);
        Assert.True(across1 <= frame.AcrossLength, $"{across1} > {frame.AcrossLength}");
    }

    [Fact]
    public void LiftsMoveIconsInwardAndDividersNeverLift()
    {
        var frame = Frame();
        var scene = DockFrames.Layout(frame, [false, true, false], Ones(2), [5.0, 9.0], 6, 1);
        Assert.Equal(5.0, scene.Slots[0].Lift);
        Assert.Equal(0.0, scene.Slots[1].Lift);
        Assert.Equal(9.0, scene.Slots[2].Lift);
    }

    // ---- what the pointer is over ----

    [Fact]
    public void HitTestingFindsTheIconUnderThePointerAndNothingInTheEmptyHeadroom()
    {
        var frame = Frame();
        var scene = DockFrames.Layout(frame, [false, false, true, false], Ones(3), Zeros(3), 6, 1);
        var mid = frame.Margin + (frame.Thickness / 2.0);
        Assert.Equal(0, DockFrames.HitSlot(frame, scene, scene.Slots[0].Center, mid, 6));
        Assert.Equal(3, DockFrames.HitSlot(frame, scene, scene.Slots[3].Center, mid, 6));
        Assert.Equal(-1, DockFrames.HitSlot(frame, scene, scene.Slots[2].Center, mid, 6));
        Assert.Equal(-1, DockFrames.HitSlot(frame, scene, scene.PillStart - 40, mid, 6));
        // Above a resting icon is empty headroom: the app beneath gets the pointer.
        Assert.Equal(-1, DockFrames.HitSlot(frame, scene, scene.Slots[0].Center, frame.Margin + frame.Thickness + 20, 6));
        Assert.False(DockFrames.IsContent(frame, scene, scene.Slots[0].Center, frame.Margin + frame.Thickness + 20, 6));
        Assert.True(DockFrames.IsContent(frame, scene, scene.PillStart + 1, mid, 6));
        Assert.False(DockFrames.IsContent(frame, scene, scene.PillStart - 1, mid, 6));
    }

    [Fact]
    public void AMagnifiedIconTakesThePointerInTheHeadroomItCovers()
    {
        var frame = Frame(_on with { IconSize = FlashTokens.Dock.IconSizeMax });
        var scene = DockFrames.Layout(frame, new bool[3], [1.0, 1.6, 1.0], Zeros(3), 6, 1);
        var above = frame.Margin + frame.Thickness + 10;
        Assert.Equal(1, DockFrames.HitSlot(frame, scene, scene.Slots[1].Center, above, 6));
        Assert.Equal(-1, DockFrames.HitSlot(frame, scene, scene.Slots[0].Center, above, 6));
    }

    [Fact]
    public void ThePointerSlotMatchesTheMagnifiersIconUnits()
    {
        var frame = Frame(icons: 4, dividers: 0);
        var scene = DockFrames.Layout(frame, new bool[4], Ones(4), Zeros(4), 6, 1);
        var first = DockFrames.PointerSlot(frame, scene.Slots[0].Center, 4, 0, 6, 1);
        var third = DockFrames.PointerSlot(frame, scene.Slots[2].Center, 4, 0, 6, 1);
        Assert.Equal(2.0, third - first, 6);
        Assert.InRange(first, 0.4, 0.6);
    }

    [Fact]
    public void TheInputBandIsTheWholeWindowOnlyWhileActiveAndOtherwiseHugsThePill()
    {
        var frame = Frame();
        var scene = DockFrames.Layout(frame, new bool[5], Ones(5), Zeros(5), 6, 1);
        var whole = new ShellRect(0, 0, frame.Window.Width, frame.Window.Height);
        Assert.Equal(whole, DockFrames.InputBand(frame, scene.PillStart, scene.PillEnd, active: true, hidden: false, 1.0));
        // Still moving while sliding away: the whole window keeps drawing until the slide settles.
        Assert.Equal(whole, DockFrames.InputBand(frame, scene.PillStart, scene.PillEnd, active: true, hidden: true, 1.0));
        var reach = (int)(FlashTokens.Dock.ShadowBlur + FlashTokens.Dock.ShadowOffset);
        var rest = DockFrames.InputBand(frame, scene.PillStart, scene.PillEnd, active: false, hidden: false, 1.0);
        Assert.Equal(frame.Window.Height, rest.Bottom);
        Assert.Equal(frame.Margin + frame.Thickness + reach, rest.Height);
        Assert.Equal((int)Math.Floor(scene.PillStart) - reach, rest.X);
        Assert.Equal((int)Math.Ceiling(scene.PillEnd) + reach, rest.Right);
        // Beside the pill the apps beneath keep the pointer.
        Assert.True(rest.X > 0 && rest.Right < frame.Window.Width);
        var hidden = DockFrames.InputBand(frame, scene.PillStart, scene.PillEnd, active: false, hidden: true, 1.0);
        Assert.Equal((int)FlashTokens.Dock.RevealStrip, hidden.Height);
        Assert.Equal(frame.Window.Height, hidden.Bottom);
        Assert.Equal((int)Math.Floor(scene.PillStart), hidden.X);
        var left = Frame(_on with { Edge = DockEdge.Left });
        var side = DockFrames.Layout(left, new bool[5], Ones(5), Zeros(5), 6, 1);
        var band = DockFrames.InputBand(left, side.PillStart, side.PillEnd, false, false, 1.0);
        Assert.Equal(0, band.X);
        Assert.Equal(left.Margin + left.Thickness + reach, band.Width);
        Assert.True(band.Y > 0 && band.Bottom < left.Window.Height);
    }

    [Fact]
    public void HidingSlidesThePillAndItsShadowFullyOffScreen()
    {
        var frame = Frame();
        Assert.True(DockFrames.SlideDistance(frame, 1.0) >= frame.Margin + frame.Thickness + FlashTokens.Dock.ShadowBlur);
    }

    [Fact]
    public void TheNamePillStaysInsideTheWindowAtTheEnds()
    {
        var frame = Frame(icons: 1, dividers: 0);
        var scene = DockFrames.Layout(frame, new bool[1], Ones(1), Zeros(1), 6, 1);
        var (a0, a1, c0, _) = DockFrames.TooltipSpan(frame, scene.Slots[0], frame.AlongLength + 50, 26, 8);
        Assert.Equal(0, a0);
        Assert.True(a1 > a0);
        Assert.Equal(frame.Margin + frame.Thickness + 8, c0);
    }

    // ---- motion ----

    [Fact]
    public void ApproachHalvesTheDistanceEachHalfLifeWhateverTheFrameRate()
    {
        Assert.Equal(0.5, DockMotion.Approach(0, 1, 0.1, 0.1), 9);
        var stepped = 0.0;
        for (var i = 0; i < 10; i++)
        {
            stepped = DockMotion.Approach(stepped, 1, 0.01, 0.1);
        }
        Assert.Equal(0.5, stepped, 9);
        Assert.Equal(0.3, DockMotion.Approach(0.3, 1, 0, 0.1));
        Assert.Equal(1, DockMotion.Approach(0.3, 1, 0.01, 0));
        Assert.Equal(1, DockMotion.Approach(double.NaN, 1, 0.01, 0.1));
    }

    [Fact]
    public void ApproachNeverOvershootsAndSnapsOnceSettled()
    {
        var v = 0.0;
        var steps = 0;
        while (v != 1.6 && steps < 1000)
        {
            var next = DockMotion.Approach(v, 1.6, 1 / 60.0, FlashTokens.Dock.MotionHalfLife);
            Assert.True(next >= v && next <= 1.6);
            v = next;
            steps++;
        }
        Assert.Equal(1.6, v);
        Assert.InRange(steps, 10, 120);
    }

    [Fact]
    public void TheLaunchBounceRisesFallsAndEndsAtRestWithLowerArcs()
    {
        const double duration = 1.0;
        Assert.Equal(0, DockMotion.Bounce(0, duration, 3));
        Assert.Equal(0, DockMotion.Bounce(duration, duration, 3));
        Assert.Equal(0, DockMotion.Bounce(-1, duration, 3));
        Assert.Equal(0, DockMotion.Bounce(0.5, 0, 3));
        var samples = Enumerable.Range(0, 1000).Select(i => DockMotion.Bounce(i / 1000.0, duration, 3)).ToArray();
        Assert.All(samples, s => Assert.InRange(s, 0, 1));
        Assert.InRange(samples.Max(), 0.99, 1.0);
        // Three arcs: three local peaks, each lower than the last.
        var peaks = new List<double>();
        for (var i = 1; i < samples.Length - 1; i++)
        {
            if (samples[i] > samples[i - 1] && samples[i] >= samples[i + 1])
            {
                peaks.Add(samples[i]);
            }
        }
        Assert.Equal(3, peaks.Count);
        Assert.True(peaks[0] > peaks[1] && peaks[1] > peaks[2]);
        Assert.Equal(FlashTokens.Dock.BounceRestitution, peaks[1] / peaks[0], 2);
    }

    [Fact]
    public void TheAnimatorStopsOnceEverythingSettles()
    {
        var animator = new DockAnimator();
        animator.Resize(3);
        Assert.False(animator.Step(0));
        animator.SetScaleTargets([1.0, 1.6, 1.0]);
        animator.TooltipTarget = 1;
        var t = 0.0;
        var frames = 0;
        while (animator.Step(t) && frames < 600)
        {
            t += 1 / 120.0;
            frames++;
        }
        Assert.InRange(frames, 5, 200);
        Assert.Equal(1.6, animator.Scale(1));
        Assert.Equal(1, animator.Tooltip);
        Assert.False(animator.Step(t + 1));
    }

    [Fact]
    public void ABounceKeepsTheClockRunningForItsDurationThenEnds()
    {
        var animator = new DockAnimator();
        animator.Resize(2);
        animator.Bounce(1, launch: true, now: 10);
        Assert.True(animator.Step(10.2));
        Assert.True(animator.Lift(1, 10.2, 22, 7) > 0);
        Assert.Equal(0, animator.Lift(0, 10.2, 22, 7));
        Assert.False(animator.Step(10 + FlashTokens.Dock.BounceDuration + 0.01));
        Assert.Equal(0, animator.Lift(1, 10 + FlashTokens.Dock.BounceDuration + 0.01, 22, 7));
        animator.Bounce(0, launch: false, now: 20);
        Assert.InRange(animator.Lift(0, 20 + (FlashTokens.Dock.HopDuration / 2), 22, 7), 6.9, 7.0);
        Assert.Equal(0, animator.Lift(5, 20, 22, 7));
    }

    [Fact]
    public void ResizingKeepsLiveValuesAndRestsNewIcons()
    {
        var animator = new DockAnimator();
        animator.Resize(2);
        animator.SetScaleTargets([1.5, 1.2]);
        animator.Snap();
        animator.Resize(4);
        Assert.Equal(1.5, animator.Scale(0));
        Assert.Equal(1.0, animator.Scale(3));
        animator.Resize(1);
        Assert.Equal(1, animator.Count);
        Assert.Equal(1.0, animator.Scale(7));
    }

    [Fact]
    public void AStalledFrameMovesLikeOneSlowFrameNotATeleport()
    {
        var animator = new DockAnimator();
        animator.Resize(1);
        _ = animator.Step(0);
        animator.HideTarget = 1;
        _ = animator.Step(30);
        Assert.InRange(animator.Hide, 0.01, 0.999);
        animator.Pause();
        _ = animator.Step(100);
        Assert.InRange(animator.Hide, 0.01, 0.999);
    }

    // ---- proportions, rules and the craft pass ----

    [Fact]
    public void ThePillPaddingIsSymmetricAlongTheDock()
    {
        var frame = Frame();
        var dividers = new[] { false, false, false, true, false, false };
        var scene = DockFrames.Layout(frame, dividers, Ones(5), Zeros(5), (int)_on.Spacing, 1);
        var first = scene.Slots[0];
        var last = scene.Slots[^1];
        var leading = first.Center - (first.Size / 2) - scene.PillStart;
        var trailing = scene.PillEnd - (last.Center + (last.Size / 2));
        Assert.Equal(leading, trailing, 6);
        Assert.Equal(FlashTokens.Dock.PaddingEnds, leading, 6);
    }

    [Fact]
    public void IconsSitAboveAMarkBandAndTheMarkSitsInIt()
    {
        var frame = Frame();
        var near = frame.IconBase - frame.Margin;
        var far = frame.Margin + frame.Thickness - (frame.IconBase + frame.IconPx);
        Assert.Equal(FlashTokens.Dock.Padding + FlashTokens.Dock.IconRaise, near);
        Assert.Equal(FlashTokens.Dock.Padding - FlashTokens.Dock.IconRaise, far);
        Assert.True(near > far);
        Assert.InRange(frame.MarkCenter, frame.Margin, frame.IconBase);
    }

    [Fact]
    public void DefaultMagnificationIsCalmAndLiftsIconsOnlyALittleAboveThePill()
    {
        Assert.InRange(FlashTokens.Dock.Magnification, 0.25, 0.45);
        Assert.True(FlashTokens.Dock.MagnificationMax <= 0.65);
        var frame = Frame(_on with { IconSize = FlashTokens.Dock.IconSizeMax });
        var peak = DockMagnifier.Scale(0, _on.Magnification, FlashTokens.Dock.MagnificationReach);
        Assert.InRange(peak, 1.25, 1.45);
        var overhang = frame.IconBase + (frame.IconPx * peak) - (frame.Margin + frame.Thickness);
        Assert.InRange(overhang, 2, 12);
    }

    [Fact]
    public void TheIconSurfaceIgnoresRunningAndFocusState()
    {
        DockWindow window = new(1, 2, null, "app.exe", "App", "Title", false);
        var idle = new DockItem(DockItemKind.App, "app", "app.exe", "App", true, [], false);
        var running = idle with { Windows = [window] };
        var front = running with { Active = true };
        Assert.Equal(DockSlotRules.IconLook(idle), DockSlotRules.IconLook(running));
        Assert.Equal(DockSlotRules.IconLook(running), DockSlotRules.IconLook(front));
        Assert.Equal(DockMark.None, DockSlotRules.Mark(idle));
        Assert.Equal(DockMark.Running, DockSlotRules.Mark(running));
        Assert.Equal(DockMark.Active, DockSlotRules.Mark(front));
        var bin = new DockItem(DockItemKind.RecycleBin, DockKeys.RecycleBin, "bin", "Bin", false, [], false);
        Assert.NotEqual(DockSlotRules.IconLook(bin), DockSlotRules.IconLook(bin with { Full = true }));
    }

    [Theory]
    [InlineData(2, false, false, 0, false, true)]
    [InlineData(-1, false, false, 0, false, false)]
    [InlineData(2, true, false, 0, false, false)]
    [InlineData(2, false, true, 0, false, false)]
    [InlineData(2, false, false, 1, false, false)]
    [InlineData(2, false, false, 0, true, false)]
    public void TheNamePillStepsAsideWhileHeldDraggedHiddenOrPreviewing(int hover, bool hidden, bool dragging, int holds, bool preview, bool shown) =>
        Assert.Equal(shown, DockSlotRules.TooltipVisible(hover, hidden, dragging, holds, preview));

    [Fact]
    public void TheRegionHasThreeStatesAndAHoverStaysActive()
    {
        Assert.Equal(DockRegion.Active, DockSlotRules.Region(engaged: true, moving: false, hidden: false));
        Assert.Equal(DockRegion.Active, DockSlotRules.Region(engaged: false, moving: true, hidden: true));
        Assert.Equal(DockRegion.Rest, DockSlotRules.Region(engaged: false, moving: false, hidden: false));
        Assert.Equal(DockRegion.Hidden, DockSlotRules.Region(engaged: false, moving: false, hidden: true));
        var frame = Frame();
        Assert.Equal(DockFrames.InputBand(frame, 10, 300, true, false, 1.0), DockFrames.InputBand(frame, 400, 900, DockRegion.Active, 1.0));
        Assert.True(DockSlotRules.NeedsPointerWatch(inside: true, hidden: false, pressed: false, holds: 0));
        Assert.False(DockSlotRules.NeedsPointerWatch(inside: false, hidden: false, pressed: false, holds: 0));
        Assert.False(DockSlotRules.NeedsPointerWatch(inside: true, hidden: false, pressed: false, holds: 1));
    }

    [Fact]
    public void AnOpenPreviewStaysOnlyOverItsIconOrItself()
    {
        Assert.True(DockSlotRules.KeepPreview("a", "a", insidePreview: false));
        Assert.True(DockSlotRules.KeepPreview("a", null, insidePreview: true));
        Assert.False(DockSlotRules.KeepPreview("a", "b", insidePreview: false));
        Assert.False(DockSlotRules.KeepPreview("a", null, insidePreview: false));
        Assert.False(DockSlotRules.KeepPreview(null, null, insidePreview: true));
    }

    [Fact]
    public void APreviewIsKeptWhollyInsideTheWorkArea()
    {
        var work = new ShellRect(0, 0, 1920, 1040);
        Assert.Equal(new ShellRect(0, 0, 400, 200), DockSlotRules.ClampInto(new ShellRect(-50, -80, 400, 200), work));
        Assert.Equal(new ShellRect(1520, 840, 400, 200), DockSlotRules.ClampInto(new ShellRect(1700, 990, 400, 200), work));
        Assert.Equal(new ShellRect(0, 10, 1920, 200), DockSlotRules.ClampInto(new ShellRect(-300, 10, 2600, 200), work));
    }

    [Fact]
    public void TheNamePillCacheKeepsTheNewestAndReleasesTheRest()
    {
        var released = new List<int>();
        var cache = new DockLru<int>(2, released.Add);
        cache.Add("a", 1);
        cache.Add("b", 2);
        Assert.True(cache.TryGet("a", out _));
        cache.Add("c", 3);
        Assert.Equal([2], released);
        Assert.False(cache.TryGet("b", out _));
        cache.Add("d", 4, inUse: "a");
        Assert.Equal([2, 3], released);
        Assert.True(cache.TryGet("a", out var a) && a == 1);
        cache.Clear();
        Assert.Equal(0, cache.Count);
        Assert.Equal(4, released.Count);
    }

    private static double[] Ones(int n) => Enumerable.Repeat(1.0, n).ToArray();

    private static double[] Zeros(int n) => new double[n];
}
