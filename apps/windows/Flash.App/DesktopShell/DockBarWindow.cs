using System.Diagnostics;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Windows.Win32.Graphics.DirectComposition;

namespace Flash.App.DesktopShell;

/// <summary>
/// One dock, drawn on the GPU: a floating glass pill on a screen edge with the app icons over it, a dot under each
/// running app (a short bright bar under the app in front), hairline dividers between the pinned, running and folder
/// sections, and a name pill over the icon under the pointer. Every piece is painted once onto a composition surface;
/// hover magnification, the launch bounce, the name pill's fade and the auto-hide slide only move and scale visuals,
/// stepped by <see cref="DockAnimator"/> on a frame clock that runs only while something moves; a pointer resting on
/// the dock costs a 200 ms check and nothing more. A focus change only swaps the small mark under an icon, never the
/// icon's own surface, and name pills are painted once per label. Everything is one DirectComposition tree on the
/// UI thread: no second compositor, so nothing can tear against the pill. The pill widens
/// along the edge and never grows across it; magnified icons rise above it into the window's headroom. Pinned icons
/// can be dragged into a new order, files and folders dropped on it are pinned or stacked, and the right button opens
/// a menu. Every look value is a design token.
/// </summary>
internal sealed unsafe partial class DockBarWindow : IDockWindowInput
{
    private readonly DockIcons _icons;
    private readonly Microsoft.UI.Dispatching.DispatcherQueue _ui;
    private readonly DockDcompHost? _host;
    private readonly DockAnimator _animator = new();
    private readonly Stopwatch _clock = Stopwatch.StartNew();
    private readonly List<DockSlotVisual> _slots = [];
    private readonly Dictionary<string, DockSlotVisual> _byKey = [];
    private readonly DockLru<(nint Surface, int Width, int Height)> _tips = new(TipCacheSize, t => DockGpu.Release((IDCompositionSurface*)t.Surface));
    private readonly Microsoft.UI.Dispatching.DispatcherQueueTimer? _pointerWatch;
    private IReadOnlyList<DockItem> _items = [];
    private DockSettings _settings = DockSettings.Default;
    private DockFrame _frame;
    private DockScene _scene = new([], 0, 0);
    private double _scale = 1.0;
    private DockLook? _look;
    private DockPillPieces _pill;
    private IDCompositionVisual*[] _pillVisuals = [];
    private (DockFrame Frame, DockLook Look)? _pillFor;
    private DockMarks _marks;
    private IDCompositionVisual* _tipVisual;
    private IDCompositionEffectGroup* _tipFade;
    private (string Text, int Width, int Height) _tip;
    private int _tipSlot = -1;
    private bool _previewOpen;
    private bool _hidden;
    private bool _running;
    private bool _moving;
    private bool _closed;

    public DockBarWindow(DockIcons icons)
    {
        _icons = icons;
        _ui = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _pointerWatch = _ui.CreateTimer();
        if (_pointerWatch is not null)
        {
            _pointerWatch.Interval = _pointerWatchInterval;
            _pointerWatch.IsRepeating = true;
            _pointerWatch.Tick += (_, _) => Guard("pointer watch", WatchPointer);
        }
        _host = DockDcompHost.Create(this);
        if (_host is null)
        {
            _closed = true;
            return;
        }
        try
        {
            IDCompositionVisual* tip;
            _host.Gpu.Composition->CreateVisual(&tip).ThrowOnFailure();
            _tipVisual = tip;
            IDCompositionEffectGroup* fade;
            _host.Gpu.Composition->CreateEffectGroup(&fade).ThrowOnFailure();
            _tipFade = fade;
            _ = _tipFade->SetOpacity(0f);
            _ = _tipVisual->SetEffect((IDCompositionEffect*)_tipFade);
            // With no reference visual, "insert above" false means above every sibling (the AddVisual page).
            _host.Root->AddVisual(_tipVisual, false, null).ThrowOnFailure();
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e))
        {
            DockPaint.LogFailure("tree", e);
        }
    }

    /// <summary>A slot was clicked (left button); the rectangle is the icon on the screen.</summary>
    public event Action<int, ShellRect>? Clicked;

    /// <summary>The pointer rests on a slot (or left them all: -1 and no rectangle).</summary>
    public event Action<int, ShellRect?>? Hovered;

    /// <summary>A right-click menu entry was picked.</summary>
    public event Action<int, DockMenuCommand>? MenuPicked;

    /// <summary>The pointer came over the dock's content or left it.</summary>
    public event Action<bool>? PointerInsideChanged;

    /// <summary>A menu, a stack list or a drag opened (true) or closed (false).</summary>
    public event Action<bool>? HoldingChanged;

    /// <summary>A pinned slot was dragged onto another slot.</summary>
    public event Action<int, int>? Reordered;

    /// <summary>A file or folder was dropped before slot <c>Index</c>.</summary>
    public event Action<string, bool, int>? Dropped;

    /// <summary>A stack entry was picked.</summary>
    public event Action<string>? StackEntryPicked;

    /// <summary>The handle of the dock's window (0 when it could not be created).</summary>
    public nint Handle => _host?.Handle ?? 0;

    /// <summary>Whether the window is closed for good.</summary>
    public bool IsClosed => _closed;

    /// <summary>Whether the window is shown.</summary>
    public bool IsVisible => _host?.IsVisible == true;

    /// <summary>Whether a menu, a stack list or a drag holds the dock open.</summary>
    public bool Holding => _holds > 0;

    /// <summary>The slots as drawn now.</summary>
    public IReadOnlyList<DockItem> Items => _items;

    private double Now => _clock.Elapsed.TotalSeconds;

    private int Gap => ShellLayout.Px(_settings.Spacing, _scale);

    private int DividerPx => Math.Max(1, ShellLayout.Px(FlashTokens.Dock.DividerThickness, _scale));

    /// <summary>Draws <paramref name="items"/> in <paramref name="frame"/>; only what changed is painted again.</summary>
    public void Render(IReadOnlyList<DockItem> items, DockSettings settings, DockFrame frame, double scale)
    {
        if (_closed || _host is null)
        {
            return;
        }
        var sizeChanged = frame.IconPx != _frame.IconPx || frame.Edge != _frame.Edge || !scale.Equals(_scale)
            || !settings.Magnification.Equals(_settings.Magnification);
        _settings = settings;
        _scale = scale > 0 ? scale : 1.0;
        _frame = frame;
        _host.Place(frame.Window);
        _look ??= DockLook.Current();
        try
        {
            if (sizeChanged)
            {
                ReleaseTip();
            }
            EnsurePill();
            // Slots are rebuilt only when their icons change; running and focus state only swap the marks below.
            if (sizeChanged || !SameSlots(items))
            {
                BuildSlots(items, sizeChanged);
            }
            // After the rebuild: a new size has already let go of every old mark, so the shared surfaces they showed
            // are replaced only once nothing shows them.
            EnsureMarks();
            _items = items;
            SyncMarks();
            _animator.Resize(IconCount());
            Retarget();
            Apply();
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e))
        {
            DockPaint.LogFailure("dock", e);
        }
    }

    /// <summary>Slides the dock away to its edge (only the reveal strip keeps the pointer) or brings it back.</summary>
    public void SetHidden(bool hidden)
    {
        if (_closed || hidden == _hidden)
        {
            return;
        }
        _hidden = hidden;
        if (hidden)
        {
            SetInside(false);
            SetHover(-1);
        }
        _animator.HideTarget = hidden ? 1 : 0;
        Retarget();
        Kick();
    }

    /// <summary>The window preview opened over this dock (true) or closed: the name pill steps aside while it shows.</summary>
    public void SetPreviewOpen(bool open)
    {
        if (_closed || open == _previewOpen)
        {
            return;
        }
        _previewOpen = open;
        Retarget();
    }

    /// <summary>Shows the window (never activating it).</summary>
    public void Show() => _host?.Show();

    /// <summary>Hides the window.</summary>
    public void Hide()
    {
        SetInside(false);
        SetHover(-1);
        _host?.Hide();
        _running = false;
        _pointerWatch?.Stop();
    }

    /// <summary>Keeps the dock above other windows, or lets a full-screen app cover it.</summary>
    public void SetTopmost(bool topmost) => _host?.SetTopmost(topmost);

    /// <summary>The icon of slot <paramref name="index"/> on the screen, as drawn now.</summary>
    public ShellRect? SlotOnScreen(int index)
    {
        if (_host is null || index < 0 || index >= _scene.Slots.Count)
        {
            return null;
        }
        var s = _scene.Slots[index];
        var r = _frame.ToWindow(s.Center - (s.Size / 2), s.Center + (s.Size / 2), s.Base + s.Lift, s.Base + s.Lift + s.Size);
        var (x, y) = _host.Origin;
        return new ShellRect(x + r.X, y + r.Y, r.Width, r.Height);
    }

    /// <summary>Applies a new appearance (and a high-contrast change): every surface is painted again.</summary>
    public void ApplyAppearance(string? appearance)
    {
        _ = appearance;
        ThemeChanged();
    }

    /// <inheritdoc />
    public void ThemeChanged()
    {
        if (_closed)
        {
            return;
        }
        // WM_SETTINGCHANGE is broadcast for many reasons; only a real change of colours repaints.
        var look = DockLook.Current();
        if (look == _look)
        {
            return;
        }
        _look = look;
        _pillFor = null;
        ReleaseTip();
        DropSlots();
        _marks.Release();
        _marks = default;
        var items = _items;
        _items = [];
        Render(items, _settings, _frame, _scale);
    }

    /// <summary>Closes the dock for good.</summary>
    public void ForceClose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _pointerWatch?.Stop();
        // The clock thread stops first, so no frame message can arrive into a half-released tree.
        _host?.StopClock();
        DropSlots();
        ReleasePill();
        _marks.Release();
        _marks = default;
        _closed = true;
        ReleaseTip();
        DockGpu.Release(_tipFade);
        _tipFade = null;
        DockGpu.Release(_tipVisual);
        _tipVisual = null;
        _host?.Dispose();
    }

    /// <inheritdoc />
    public void Frame()
    {
        if (_closed)
        {
            return;
        }
        var moving = _animator.Step(Now);
        // One more layout after the last moving frame, so the region shrinks once everything has settled.
        if (moving || _moving)
        {
            _moving = moving;
            Apply();
        }
        // The clock runs only while something moves; a pointer resting on the dock is watched by the slow timer.
        if (!moving)
        {
            _running = false;
            _host?.StopClock();
            _animator.Pause();
        }
    }

    // A pointer that slipped off through the transparent headroom sends no message; this slow check finds it.
    private void WatchPointer()
    {
        if (_closed || !_inside)
        {
            _pointerWatch?.Stop();
            return;
        }
        if (DockSlotRules.NeedsPointerWatch(_inside, _hidden, _press is not null, _holds))
        {
            PollPointer();
        }
    }

    // Timer ticks and loader callbacks run straight off the UI queue, where an escaping exception is fatal to the
    // whole app: a failure is logged by type and the dock carries on.
    private static void Guard(string what, Action action)
    {
        try
        {
            action();
        }
        catch (Exception e)
        {
            Flash.Kit.Support.AppLog.Warn($"dock {what} failed type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    // Starts the frame clock when something will move.
    private void Kick()
    {
        if (_closed || _host is null || !_host.IsVisible)
        {
            _animator.Snap();
            Apply();
            return;
        }
        _moving = true;
        if (!_running)
        {
            _running = true;
            _ = _animator.Step(Now);
            _host.StartClock();
        }
    }

    // The tree holds its own reference to every child, so a slot leaves the tree before it is released.
    private void DropSlots()
    {
        foreach (var slot in _slots)
        {
            if (_host is not null && _host.Root is not null && !slot.Released)
            {
                _ = _host.Root->RemoveVisual(slot.Visual);
                if (slot.Indicator is not null)
                {
                    _ = _host.Root->RemoveVisual(slot.Indicator);
                }
            }
            slot.Release();
        }
        _slots.Clear();
        _byKey.Clear();
    }

    private int IconCount() => _items.Count(i => i.Kind != DockItemKind.Divider);

    private bool SameSlots(IReadOnlyList<DockItem> items)
    {
        if (items.Count != _slots.Count)
        {
            return false;
        }
        for (var i = 0; i < items.Count; i++)
        {
            if (_slots[i].Look != DockSlotRules.IconLook(items[i]))
            {
                return false;
            }
        }
        return true;
    }

    // The surfaces each slot needs: kept by key while the slot looks the same, painted again otherwise.
    private void BuildSlots(IReadOnlyList<DockItem> items, bool resized)
    {
        var host = _host!;
        var look = _look!;
        var keep = new Dictionary<string, DockSlotVisual>(_byKey);
        if (resized)
        {
            // A new size paints every surface again.
            foreach (var old in keep.Values)
            {
                _ = host.Root->RemoveVisual(old.Visual);
                if (old.Indicator is not null)
                {
                    _ = host.Root->RemoveVisual(old.Indicator);
                }
                old.Release();
            }
            keep.Clear();
            _slots.Clear();
        }
        foreach (var slot in _slots)
        {
            _ = host.Root->RemoveVisual(slot.Visual);
            if (slot.Indicator is not null)
            {
                _ = host.Root->RemoveVisual(slot.Indicator);
            }
        }
        var next = new List<DockSlotVisual>(items.Count);
        var surfacePx = SurfacePx();
        var margin = ShellLayout.Px(FlashTokens.Dock.HaloSpread, _scale) * 2;
        foreach (var item in items)
        {
            var key = item.Kind == DockItemKind.Divider ? $"divider:{next.Count}" : item.Key;
            if (keep.Remove(key, out var reused) && reused.Look == DockSlotRules.IconLook(item))
            {
                next.Add(reused);
                continue;
            }
            reused?.Release();
            next.Add(NewSlot(host, look, item, surfacePx, margin));
        }
        foreach (var gone in keep.Values)
        {
            // Every kept slot was taken out of the tree above; its mark too.
            gone.Release();
        }
        _slots.Clear();
        _slots.AddRange(next);
        _byKey.Clear();
        for (var i = 0; i < _slots.Count; i++)
        {
            var key = items[i].Kind == DockItemKind.Divider ? $"divider:{i}" : items[i].Key;
            _byKey[key] = _slots[i];
            // Icons over the pill, indicators under the icons, the name pill above everything.
            host.Root->AddVisual(_slots[i].Visual, false, _tipVisual).ThrowOnFailure();
            if (_slots[i].Indicator is not null)
            {
                host.Root->AddVisual(_slots[i].Indicator, false, _slots[i].Visual).ThrowOnFailure();
            }
        }
    }

    private DockSlotVisual NewSlot(DockDcompHost host, DockLook look, DockItem item, int surfacePx, int margin)
    {
        var slot = new DockSlotVisual(host.Gpu, item, surfacePx, margin);
        if (item.Kind == DockItemKind.Divider)
        {
            var length = (int)Math.Round(_frame.IconPx * FlashTokens.Dock.DividerLength);
            slot.SetContent(DockGlass.Divider(host.Gpu, look, _frame.Edge, DividerPx, length), DividerPx, length);
            return slot;
        }
        var total = surfacePx + (2 * margin);
        // A picture loaded before is painted at once, with no layout pass: this runs mid-rebuild, while the slot
        // list, the items and the animator do not agree yet.
        if (item.Kind == DockItemKind.App && _icons.TryGetCached(item, surfacePx, out var cached) && cached is not null)
        {
            slot.SetContent(DockGlass.Icon(host.Gpu, look, item, cached, surfacePx, margin, _scale), total, total);
            return slot;
        }
        slot.SetContent(DockGlass.Icon(host.Gpu, look, item, null, surfacePx, margin, _scale), total, total);
        // Stacks and the Recycle Bin are drawn glyphs; only apps wait for their own picture, which always arrives
        // later from the loader, once the rebuild is done.
        if (item.Kind == DockItemKind.App)
        {
            _icons.Get(item, surfacePx, pixels => Guard("icon", () =>
            {
                if (pixels is null || _closed || slot.Released || _host is null || _host.Root is null)
                {
                    return;
                }
                try
                {
                    slot.SetContent(DockGlass.Icon(_host.Gpu, _look ?? look, item, pixels, surfacePx, margin, _scale), total, total);
                    Apply();
                }
                catch (Exception e) when (DockPaint.IsGpuFailure(e))
                {
                    DockPaint.LogFailure("icon", e);
                }
            }));
        }
        return slot;
    }

    // Icons are painted once at the size a fully magnified icon reaches, so magnification never blurs them.
    private int SurfacePx() => (int)Math.Ceiling(_frame.IconPx * (1 + (_settings.Magnify ? _settings.Magnification : 0)));

    private void EnsurePill()
    {
        var host = _host!;
        var key = (_frame with { Window = default, PillCenter = 0, Shown = default }, _look!);
        if (_pillFor == key)
        {
            return;
        }
        ReleasePill();
        _pill = DockGlass.Pill(host.Gpu, _look!, _frame.Edge, _frame.Thickness, _scale);
        var surfaces = new[] { _pill.Start, _pill.Center, _pill.End };
        _pillVisuals = new IDCompositionVisual*[3];
        for (var i = 0; i < 3; i++)
        {
            IDCompositionVisual* visual;
            host.Gpu.Composition->CreateVisual(&visual).ThrowOnFailure();
            // The caps carry their own antialiasing; a hard border keeps the joins seamless, and the one-pixel
            // centre is stretched without filtering so it never smears.
            _ = visual->SetBorderMode(DCOMPOSITION_BORDER_MODE.DCOMPOSITION_BORDER_MODE_HARD);
            if (i == 1)
            {
                _ = visual->SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE.DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
            }
            visual->SetContent((Windows.Win32.System.Com.IUnknown*)surfaces[i]).ThrowOnFailure();
            // The pill sits at the bottom of the tree, under the icons: with no reference visual, "insert above"
            // true means below every sibling.
            host.Root->AddVisual(visual, true, null).ThrowOnFailure();
            _pillVisuals[i] = visual;
        }
        _pillFor = key;
    }

    private void ReleasePill()
    {
        foreach (var visual in _pillVisuals)
        {
            if (_host is not null && _host.Root is not null && !_closed)
            {
                _ = _host.Root->RemoveVisual(visual);
            }
            DockGpu.Release(visual);
        }
        _pillVisuals = [];
        _pill.Release();
        _pill = default;
        _pillFor = null;
    }

    // The cache owns the painted name pills; the visual holds its own reference to the one it shows.
    private void ReleaseTip()
    {
        if (_tipVisual is not null)
        {
            _ = _tipVisual->SetContent(null);
        }
        _tips.Clear();
        _tip = default;
    }

    // The two shared mark surfaces for this size, edge and theme.
    private void EnsureMarks()
    {
        var key = (_frame.Edge, _scale, _look!);
        if (_marks.Key == key && _marks.Dot.Surface != 0)
        {
            return;
        }
        _marks.Release();
        _marks = default;
        var gpu = _host!.Gpu;
        var dot = DockGlass.Indicator(gpu, _look!, _frame.Edge, false, _scale);
        try
        {
            var active = DockGlass.Indicator(gpu, _look!, _frame.Edge, true, _scale);
            _marks = new DockMarks(key, dot, active);
        }
        catch
        {
            DockGpu.Release((IDCompositionSurface*)dot.Surface);
            throw;
        }
    }

    // Gives every slot the mark its item asks for now; an icon never repaints for it.
    private void SyncMarks()
    {
        var host = _host!;
        for (var i = 0; i < _slots.Count && i < _items.Count; i++)
        {
            var slot = _slots[i];
            var mark = _items[i].Kind == DockItemKind.Divider ? DockMark.None : DockSlotRules.Mark(_items[i]);
            if (slot.Released || slot.Mark == mark)
            {
                continue;
            }
            if (slot.Indicator is not null)
            {
                _ = host.Root->RemoveVisual(slot.Indicator);
            }
            var shape = mark switch
            {
                DockMark.Active => _marks.Active,
                DockMark.Running => _marks.Dot,
                _ => default,
            };
            slot.SetIndicator(mark, (IDCompositionSurface*)shape.Surface, shape.Along, shape.Across);
            if (slot.Indicator is not null)
            {
                // Under its icon: with a reference visual, "insert above" false means just below it.
                host.Root->AddVisual(slot.Indicator, false, slot.Visual).ThrowOnFailure();
            }
        }
    }

    private const int TipCacheSize = 32;

    private static readonly TimeSpan _pointerWatchInterval = TimeSpan.FromMilliseconds(200);

    private bool _disposed;
}
