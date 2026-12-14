using Flash.Design;
using Flash.Kit.DesktopShell;
using Windows.Win32.Graphics.DirectComposition;
using Windows.Win32.System.Com;

namespace Flash.App.DesktopShell;

/// <summary>Where every visual goes this frame: the pill pieces around the live row, each icon scaled and lifted,
/// its running mark beneath it, the dividers, the name pill, the slide, and the input region.</summary>
internal sealed unsafe partial class DockBarWindow
{
    // Sets the animator's targets from the pointer and the dock's state, and starts the clock when they moved.
    private void Retarget()
    {
        var icons = IconCount();
        var dividers = _items.Count - icons;
        double? pointer = _inside && !_hidden && !_dragging && _holds == 0
            ? DockFrames.PointerSlot(_frame, _pointerAlong, icons, dividers, Gap, DividerPx)
            : null;
        _animator.SetScaleTargets(DockMagnifier.Scales(icons, pointer, _settings.Magnification, _settings.Magnify));
        _animator.TooltipTarget = DockSlotRules.TooltipVisible(_hover, _hidden, _dragging, _holds, _previewOpen) ? 1 : 0;
        Kick();
    }

    private void Apply()
    {
        if (_closed || _host is null || _host.Root is null)
        {
            return;
        }
        var now = Now;
        var icons = IconCount();
        var scales = new double[icons];
        var lifts = new double[icons];
        var bounce = ShellLayout.Px(FlashTokens.Dock.BounceHeight, _scale);
        var hop = ShellLayout.Px(FlashTokens.Dock.HopHeight, _scale);
        for (var i = 0; i < icons; i++)
        {
            scales[i] = _animator.Scale(i);
            lifts[i] = _animator.Lift(i, now, bounce, hop);
        }
        var dividers = _items.Select(i => i.Kind == DockItemKind.Divider).ToList();
        var scene = DockFrames.Layout(_frame, dividers, scales, lifts, Gap, DividerPx);
        if (_dragging && _press is { } press && press.Slot < scene.Slots.Count)
        {
            // The dragged icon follows the pointer along the dock, lifted a little off the pill.
            var slots = scene.Slots.ToArray();
            slots[press.Slot] = slots[press.Slot] with { Center = slots[press.Slot].Center + (_pointerAlong - press.Along), Lift = hop };
            scene = scene with { Slots = slots };
        }
        _scene = scene;
        // The three pieces share one whole-pixel span, so the joins never fall between pixels.
        var pillStart = Math.Round(scene.PillStart);
        var pillEnd = Math.Max(pillStart + (2 * _pill.Cap), Math.Round(scene.PillEnd));
        PlacePill(pillStart, pillEnd);
        for (var i = 0; i < _slots.Count && i < scene.Slots.Count; i++)
        {
            PlaceSlot(_slots[i], scene.Slots[i]);
        }
        PlaceTip(scene);
        var slide = (float)(_animator.Hide * DockFrames.SlideDistance(_frame, _scale));
        var root = _host.Root;
        _ = root->SetOffsetX(_frame.Edge switch { DockEdge.Left => -slide, DockEdge.Right => slide, _ => 0f });
        _ = root->SetOffsetY(_frame.Edge == DockEdge.Bottom ? slide : 0f);
        // A region clips drawing too: it stays whole while anything still moves, and shrinks to the hidden strip only
        // once the slide is done. It has three states only, so a hover never touches it frame by frame.
        var region = DockSlotRules.Region(_inside || _holds > 0 || _press is not null, _moving, _hidden);
        _host.SetRegion(DockFrames.InputBand(_frame, pillStart, pillEnd, region, _scale));
        _host.Commit();
    }

    private void PlacePill(double pillStart, double pillEnd)
    {
        if (_pillVisuals.Length != 3)
        {
            return;
        }
        var cap = _pill.Cap;
        var extent = _pill.Extent;
        var c0 = _frame.Margin - extent;
        var c1 = _frame.Margin + _frame.Thickness + extent;
        var stretch = Math.Max(0, pillEnd - pillStart - (2 * cap));
        var start = _frame.ToWindow(pillStart - extent, pillStart + cap, c0, c1);
        var mid = _frame.ToWindow(pillStart + cap, pillStart + cap + 1, c0, c1);
        var end = _frame.ToWindow(pillEnd - cap, pillEnd + extent, c0, c1);
        Offset(_pillVisuals[0], start.X, start.Y);
        var along = (float)stretch;
        var origin = _frame.ToWindow(pillStart + cap, pillStart + cap + stretch, c0, c1);
        var matrix = _frame.Vertical
            ? DockPaint.Matrix(1, 0, 0, along, origin.X, (float)(pillStart + cap))
            : DockPaint.Matrix(along, 0, 0, 1, (float)(pillStart + cap), mid.Y);
        _ = _pillVisuals[1]->SetTransform(&matrix);
        Offset(_pillVisuals[2], end.X, end.Y);
    }

    private void PlaceSlot(DockSlotVisual slot, DockSlotPlace place)
    {
        if (place.Divider)
        {
            var across0 = _frame.Margin + ((_frame.Thickness - slot.Across) / 2.0);
            var r = _frame.ToWindow(place.Center - (slot.Along / 2.0), place.Center + (slot.Along / 2.0), across0, across0 + slot.Across);
            Offset(slot.Visual, r.X, r.Y);
            return;
        }
        var surface = slot.Along - (2 * slot.Margin);
        var k = (float)(place.Size / Math.Max(1, surface));
        var icon = _frame.ToWindow(place.Center - (place.Size / 2), place.Center + (place.Size / 2), place.Base + place.Lift, place.Base + place.Lift + place.Size);
        // The window-local icon rectangle is whole pixels; the exact edge comes from the centre and size.
        var (x, y) = _frame.Vertical
            ? ((double)icon.X, place.Center - (place.Size / 2))
            : (place.Center - (place.Size / 2), (double)icon.Y);
        var m = DockPaint.Matrix(k, 0, 0, k, (float)(x - (slot.Margin * k)), (float)(y - (slot.Margin * k)));
        _ = slot.Visual->SetTransform(&m);
        if (slot.Indicator is not null)
        {
            var across = _frame.MarkCenter;
            var r = _frame.ToWindow(place.Center - (slot.IndicatorAlong / 2.0), place.Center + (slot.IndicatorAlong / 2.0),
                across - (slot.IndicatorAcross / 2.0), across + (slot.IndicatorAcross / 2.0));
            Offset(slot.Indicator, r.X, r.Y);
        }
    }

    private void PlaceTip(DockScene scene)
    {
        if (_tipVisual is null || _tipFade is null)
        {
            return;
        }
        if (_hover >= 0 && _hover < _items.Count && _hover < scene.Slots.Count)
        {
            _tipSlot = _hover;
            var label = _items[_hover].Label;
            if (label != _tip.Text && _host is not null && _look is not null)
            {
                if (!_tips.TryGet(label, out var tip))
                {
                    var (surface, width, height) = DockGlyphs.Tooltip(_host.Gpu, _look, label, _scale);
                    tip = (surface, width, height);
                    _tips.Add(label, tip, _tip.Text);
                }
                _tip = (label, tip.Width, tip.Height);
                _ = _tipVisual->SetContent((IUnknown*)tip.Surface);
            }
        }
        if (_tipSlot >= 0 && _tipSlot < scene.Slots.Count && _tip.Width > 0)
        {
            var gap = ShellLayout.Px(FlashTokens.Dock.TooltipGap, _scale);
            var (a0, a1, c0, c1) = DockFrames.TooltipSpan(_frame, scene.Slots[_tipSlot], _tip.Width, _tip.Height, gap);
            var r = _frame.ToWindow(a0, a1, c0, c1);
            Offset(_tipVisual, r.X, r.Y);
        }
        _ = _tipFade->SetOpacity((float)_animator.Tooltip);
    }

    private static void Offset(IDCompositionVisual* visual, double x, double y)
    {
        var m = DockPaint.Matrix(1, 0, 0, 1, (float)x, (float)y);
        _ = visual->SetTransform(&m);
    }
}

/// <summary>The two mark surfaces every slot of one dock shares (a dot, and the bar under the app in front), for
/// one edge, scale and theme; each mark visual holds its own reference to the surface it shows.</summary>
internal readonly unsafe struct DockMarks((DockEdge, double, DockLook) key, (nint Surface, int Along, int Across) dot, (nint Surface, int Along, int Across) active)
{
    public (DockEdge Edge, double Scale, DockLook Look)? Key { get; } = key;

    public (nint Surface, int Along, int Across) Dot { get; } = dot;

    public (nint Surface, int Along, int Across) Active { get; } = active;

    public void Release()
    {
        DockGpu.Release((IDCompositionSurface*)Dot.Surface);
        DockGpu.Release((IDCompositionSurface*)Active.Surface);
    }
}

/// <summary>One slot's visuals: its icon (or divider) and, for a running app, its mark.</summary>
internal sealed unsafe class DockSlotVisual
{
    private readonly DockGpu _gpu;
    private IDCompositionSurface* _surface;

    public DockSlotVisual(DockGpu gpu, DockItem item, int surfacePx, int margin)
    {
        _gpu = gpu;
        Look = DockSlotRules.IconLook(item);
        Margin = item.Kind == DockItemKind.Divider ? 0 : margin;
        IDCompositionVisual* visual;
        gpu.Composition->CreateVisual(&visual).ThrowOnFailure();
        Visual = visual;
        _ = surfacePx;
    }

    /// <summary>What the icon surface depends on; it is painted again only when this changes, never for a focus
    /// change.</summary>
    public DockIconLook Look { get; }

    /// <summary>The mark the slot shows now.</summary>
    public DockMark Mark { get; private set; }

    /// <summary>The icon or divider visual.</summary>
    public IDCompositionVisual* Visual { get; private set; }

    /// <summary>The running mark's visual, or null.</summary>
    public IDCompositionVisual* Indicator { get; private set; }

    /// <summary>The content's size along the dock (pixels, halo margin included).</summary>
    public int Along { get; private set; }

    /// <summary>The content's size across the dock.</summary>
    public int Across { get; private set; }

    /// <summary>The halo margin around an icon.</summary>
    public int Margin { get; }

    /// <summary>The mark's size along the dock.</summary>
    public int IndicatorAlong { get; private set; }

    /// <summary>The mark's size across the dock.</summary>
    public int IndicatorAcross { get; private set; }

    /// <summary>Whether the slot is gone.</summary>
    public bool Released { get; private set; }

    /// <summary>Swaps the slot's content for a new surface (the old one is released).</summary>
    public void SetContent(IDCompositionSurface* surface, int along, int across)
    {
        if (Released)
        {
            DockGpu.Release(surface);
            return;
        }
        Visual->SetContent((IUnknown*)surface).ThrowOnFailure();
        DockGpu.Release(_surface);
        _surface = surface;
        Along = along;
        Across = across;
    }

    /// <summary>Swaps the slot's mark for one showing the shared <paramref name="surface"/> (none: null); the
    /// parent has already taken the old mark out of the tree.</summary>
    public void SetIndicator(DockMark mark, IDCompositionSurface* surface, int along, int across)
    {
        if (Released)
        {
            return;
        }
        DockGpu.Release(Indicator);
        Indicator = null;
        Mark = DockMark.None;
        if (mark == DockMark.None || surface is null)
        {
            return;
        }
        IDCompositionVisual* visual;
        _gpu.Composition->CreateVisual(&visual).ThrowOnFailure();
        var hr = visual->SetContent((IUnknown*)surface);
        if (hr.Failed)
        {
            DockGpu.Release(visual);
            hr.ThrowOnFailure();
        }
        Indicator = visual;
        Mark = mark;
        IndicatorAlong = along;
        IndicatorAcross = across;
    }

    /// <summary>Releases the visuals and surfaces (their parent drops them first).</summary>
    public void Release()
    {
        if (Released)
        {
            return;
        }
        Released = true;
        DockGpu.Release(Visual);
        Visual = null;
        DockGpu.Release(_surface);
        _surface = null;
        DockGpu.Release(Indicator);
        Indicator = null;
    }
}
