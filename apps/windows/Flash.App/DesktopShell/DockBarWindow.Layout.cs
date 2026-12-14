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
        _animator.TooltipTarget = _hover >= 0 && !_hidden && !_dragging && _holds == 0 ? 1 : 0;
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
        // The three pieces and the backdrop share one whole-pixel span, so the joins never fall between pixels.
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
        // once the slide is done.
        var active = _inside || _holds > 0 || _press is not null || _moving;
        _host.SetRegion(DockFrames.InputBand(_frame, pillStart, pillEnd, active, _hidden && !_moving, _scale));
        var pill = _frame.ToWindow(pillStart, pillEnd, _frame.Margin, _frame.Margin + _frame.Thickness);
        _backdrop?.Update(pill, PillRadius(), _frame.Edge, slide, _animator.Hide < 1);
        _host.Commit();
    }

    private int PillRadius() => Math.Min(ShellLayout.Px(FlashTokens.Dock.PillRadius, _scale), _frame.Thickness / 2);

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
            var across = _frame.Margin + (_frame.Padding / 2.0);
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
                ReleaseTip();
                var (surface, width, height) = DockGlyphs.Tooltip(_host.Gpu, _look, label, _scale);
                _tipSurface = (IDCompositionSurface*)surface;
                _tip = (label, width, height);
                _ = _tipVisual->SetContent((IUnknown*)_tipSurface);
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

/// <summary>One slot's visuals: its icon (or divider) and, for a running app, its mark.</summary>
internal sealed unsafe class DockSlotVisual
{
    private readonly DockGpu _gpu;
    private IDCompositionSurface* _surface;
    private IDCompositionSurface* _indicatorSurface;

    public DockSlotVisual(DockGpu gpu, DockItem item, int surfacePx, int margin)
    {
        _gpu = gpu;
        Look = LookOf(item);
        Margin = item.Kind == DockItemKind.Divider ? 0 : margin;
        IDCompositionVisual* visual;
        gpu.Composition->CreateVisual(&visual).ThrowOnFailure();
        Visual = visual;
        _ = surfacePx;
    }

    /// <summary>What the slot's surfaces depend on; a slot is painted again only when this changes.</summary>
    public (DockItemKind Kind, string Key, bool Running, bool Active, bool Full) Look { get; }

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

    /// <summary>The look key of an item.</summary>
    public static (DockItemKind, string, bool, bool, bool) LookOf(DockItem item) => (item.Kind, item.Key, item.Running, item.Active, item.Full);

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

    /// <summary>Gives the slot a running mark.</summary>
    public void SetIndicator(IDCompositionSurface* surface, int along, int across)
    {
        IDCompositionVisual* visual;
        _gpu.Composition->CreateVisual(&visual).ThrowOnFailure();
        visual->SetContent((IUnknown*)surface).ThrowOnFailure();
        Indicator = visual;
        _indicatorSurface = surface;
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
        DockGpu.Release(_indicatorSurface);
        _indicatorSurface = null;
    }
}
