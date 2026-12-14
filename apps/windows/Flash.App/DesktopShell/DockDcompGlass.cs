using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Look;
using Windows.Win32.Graphics.Direct2D;
using Windows.Win32.Graphics.Direct2D.Common;
using Windows.Win32.Graphics.DirectComposition;
using Windows.Win32.Graphics.Gdi;

namespace Flash.App.DesktopShell;

/// <summary>Every colour and strength the dock paints with, resolved once per theme from the tokens (through the
/// active theme and accent), or from the system colours in high contrast, where nothing is translucent.</summary>
internal sealed record DockLook(
    bool Dark,
    bool Contrast,
    uint Base,
    uint Highlight,
    uint Rim,
    uint Shadow,
    uint Divider,
    uint Dot,
    uint Accent,
    uint TipBg,
    uint TipRim,
    uint TipText,
    uint Folder,
    uint Paper,
    uint Glyph)
{
    /// <summary>The look for the active theme now.</summary>
    public static DockLook Current()
    {
        var theme = ActiveTheme.Current;
        var dark = theme.IsDark;
        if (DockPaint.HighContrast())
        {
            var window = DockPaint.SystemRgb(SYS_COLOR_INDEX.COLOR_WINDOW);
            var text = DockPaint.SystemRgb(SYS_COLOR_INDEX.COLOR_WINDOWTEXT);
            var highlight = DockPaint.SystemRgb(SYS_COLOR_INDEX.COLOR_HIGHLIGHT);
            return new DockLook(dark, true, window, window, text, window, text, text, highlight, window, text, text, highlight, window, text);
        }
        uint Pick(ThemedColor role)
        {
            var c = theme.Remap(role);
            return dark ? c.Dark : c.Light;
        }
        return new DockLook(
            dark,
            false,
            Pick(FlashTokens.Color.Bg.Window),
            Pick(FlashTokens.Color.Chrome.Highlight),
            Pick(FlashTokens.Color.Stroke.Overlay),
            Pick(FlashTokens.Color.Chrome.Shadow),
            Pick(FlashTokens.Color.Stroke.Overlay),
            Pick(FlashTokens.Color.Text.Primary),
            Pick(FlashTokens.Color.Accent.Fill),
            Pick(FlashTokens.Color.Hud.Bg),
            Pick(FlashTokens.Color.Hud.Border),
            Pick(FlashTokens.Color.Hud.Text),
            Pick(FlashTokens.Color.AccentPalette.Blue.Fill),
            Pick(FlashTokens.Color.Chrome.Highlight),
            Pick(FlashTokens.Color.Text.Secondary));
    }
}

/// <summary>The three pieces of the pill: two caps and a one-pixel centre the compositor stretches.</summary>
internal readonly unsafe struct DockPillPieces(IDCompositionSurface* start, IDCompositionSurface* center, IDCompositionSurface* end, int cap, int extent)
{
    /// <summary>The cap at the start of the dock.</summary>
    public IDCompositionSurface* Start { get; } = start;

    /// <summary>The one-pixel centre.</summary>
    public IDCompositionSurface* Center { get; } = center;

    /// <summary>The cap at the end.</summary>
    public IDCompositionSurface* End { get; } = end;

    /// <summary>A cap's length along the dock (the pill's corner radius and a pixel).</summary>
    public int Cap { get; } = cap;

    /// <summary>The shadow's reach past the pill on every side.</summary>
    public int Extent { get; } = extent;

    /// <summary>Releases the surfaces.</summary>
    public void Release()
    {
        DockGpu.Release(Start);
        DockGpu.Release(Center);
        DockGpu.Release(End);
    }
}

/// <summary>
/// Paints the dock's glass once per size and theme: the pill as two caps and a one-pixel centre (OpenTaskbar's
/// three-piece pill, so widening the pill is a transform, never a redraw), each with the ambient shadow, a depth
/// gradient, the top-edge specular highlight and the 1 px rim; and the small pieces on it. Pieces are painted in a
/// canonical bottom-dock frame (along = x, the screen edge below) and turned for side docks.
/// </summary>
internal static unsafe class DockGlass
{
    /// <summary>The canonical-to-surface transform for a piece of a dock on <paramref name="edge"/> whose canonical
    /// height (across the dock) is <paramref name="across"/>.</summary>
    public static D2D_MATRIX_3X2_F Orient(DockEdge edge, float across) => edge switch
    {
        // The screen edge (canonical bottom) turns to the left: x = across - v, y = u.
        DockEdge.Left => DockPaint.Matrix(0, 1, -1, 0, across, 0),
        // The screen edge turns to the right: x = v, y = u.
        DockEdge.Right => DockPaint.Matrix(0, 1, 1, 0, 0, 0),
        _ => DockPaint.Identity,
    };

    /// <summary>A surface size for a canonical width and height on <paramref name="edge"/>.</summary>
    public static (int Width, int Height) Size(DockEdge edge, int along, int across) =>
        DockLayout.IsVertical(edge) ? (across, along) : (along, across);

    /// <summary>Paints the three pill pieces for a pill <paramref name="thickness"/> thick.</summary>
    public static DockPillPieces Pill(DockGpu gpu, DockLook look, DockEdge edge, int thickness, double scale, bool backdrop)
    {
        var radius = Math.Min(ShellLayout.Px(FlashTokens.Dock.PillRadius, scale), thickness / 2);
        var cap = Math.Max(2, radius + 1);
        var extent = ShellLayout.Px(FlashTokens.Dock.ShadowBlur + FlashTokens.Dock.ShadowOffset, scale);
        var across = thickness + (2 * extent);
        // A virtual pill long enough that its centre column is straight.
        var virtualLength = (2 * cap) + (4 * extent);
        IDCompositionSurface* start = null, center = null, end = null;
        try
        {
            var (sw, sh) = Size(edge, extent + cap, across);
            start = DockPaint.Surface(gpu, sw, sh, c => PaintPill(gpu, c, look, edge, across, extent, extent, virtualLength, thickness, radius, scale, backdrop));
            var (cw, ch) = Size(edge, 1, across);
            center = DockPaint.Surface(gpu, cw, ch, c => PaintPill(gpu, c, look, edge, across, -virtualLength / 2f, extent, virtualLength, thickness, radius, scale, backdrop));
            var (ew, eh) = Size(edge, extent + cap, across);
            end = DockPaint.Surface(gpu, ew, eh, c => PaintPill(gpu, c, look, edge, across, cap - virtualLength, extent, virtualLength, thickness, radius, scale, backdrop));
            return new DockPillPieces(start, center, end, cap, extent);
        }
        catch
        {
            DockGpu.Release(start);
            DockGpu.Release(center);
            DockGpu.Release(end);
            throw;
        }
    }

    // One pill drawn from canonical x = left; the surface shows whichever part of it falls inside.
    private static void PaintPill(DockGpu gpu, DockCanvas canvas, DockLook look, DockEdge edge, int across, float left, int top, int length, int thickness, int radius, double scale, bool backdrop)
    {
        canvas.Transform(Orient(edge, across));
        var dc = canvas.Dc;
        var right = left + length;
        var bottom = top + thickness;
        var pill = DockPaint.Round(left, top, right, bottom, radius);
        var tint = look.Contrast ? 1.0 : backdrop ? FlashTokens.Dock.GlassTintOpacity : FlashTokens.Dock.GlassSolidOpacity;
        if (!look.Contrast)
        {
            var shapeRect = pill;
            var shape = DockPaint.Record(canvas, () =>
            {
                var black = DockPaint.Solid(dc, DockPaint.Color(look.Shadow, 1));
                var r = shapeRect;
                dc->FillRoundedRectangle(&r, (ID2D1Brush*)black);
                DockGpu.Release(black);
            });
            try
            {
                DockPaint.Shadow(canvas, (ID2D1Image*)shape, ShellLayout.Px(FlashTokens.Dock.ShadowBlur, scale),
                    DockPaint.Color(look.Shadow, FlashTokens.Dock.ShadowOpacity), 0, ShellLayout.Px(FlashTokens.Dock.ShadowOffset, scale));
            }
            finally
            {
                DockGpu.Release(shape);
            }
            // The shadow stays outside the glass: under a translucent pill it would only darken the desktop seen through.
            var clear = default(D2D1_COLOR_F);
            var eraser = DockPaint.Solid(dc, clear);
            dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND.D2D1_PRIMITIVE_BLEND_COPY);
            dc->FillRoundedRectangle(&pill, (ID2D1Brush*)eraser);
            dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND.D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            DockGpu.Release(eraser);
        }
        // Depth: a touch brighter at the top, the window colour at the bottom.
        ReadOnlySpan<D2D1_GRADIENT_STOP> depth =
        [
            DockPaint.Stop(0, DockPaint.Mix(look.Base, look.Highlight, look.Contrast ? 0 : FlashTokens.Dock.GlassDepth, tint)),
            DockPaint.Stop(1, DockPaint.Color(look.Base, tint)),
        ];
        var fill = DockPaint.Linear(dc, DockPaint.Point(0, top), DockPaint.Point(0, bottom), depth);
        dc->FillRoundedRectangle(&pill, (ID2D1Brush*)fill);
        DockGpu.Release(fill);
        if (!look.Contrast)
        {
            // The specular edge: a hairline just inside the top rim, fading out before the pill's middle.
            var hair = Math.Max(1f, (float)scale);
            var shine = look.Dark ? FlashTokens.Dock.SpecularOpacity : FlashTokens.Dock.SpecularOpacityLight;
            ReadOnlySpan<D2D1_GRADIENT_STOP> fade =
            [
                DockPaint.Stop(0, DockPaint.Color(look.Highlight, shine)),
                DockPaint.Stop(0.5f, DockPaint.Color(look.Highlight, shine * FlashTokens.Dock.SpecularMidShare)),
                DockPaint.Stop(1, DockPaint.Color(look.Highlight, 0)),
            ];
            var specular = DockPaint.Linear(dc, DockPaint.Point(0, top + hair), DockPaint.Point(0, top + (thickness * (float)FlashTokens.Dock.SpecularReach)), fade);
            var inner = DockPaint.Round(left + (hair * 1.5f), top + (hair * 1.5f), right - (hair * 1.5f), bottom - (hair * 1.5f), Math.Max(1, radius - (hair * 1.5f)));
            dc->DrawRoundedRectangle(&inner, (ID2D1Brush*)specular, hair, null);
            DockGpu.Release(specular);
        }
        var rimWidth = Math.Max(1f, (float)scale);
        var rim = DockPaint.Solid(dc, DockPaint.Color(look.Rim, look.Contrast ? 1 : FlashTokens.Dock.RimOpacity));
        var outline = DockPaint.Round(left + (rimWidth / 2), top + (rimWidth / 2), right - (rimWidth / 2), bottom - (rimWidth / 2), radius - (rimWidth / 2));
        dc->DrawRoundedRectangle(&outline, (ID2D1Brush*)rim, rimWidth, null);
        DockGpu.Release(rim);
        _ = gpu;
    }

    /// <summary>A divider: a short rounded hairline across the pill, <paramref name="length"/> long.</summary>
    public static IDCompositionSurface* Divider(DockGpu gpu, DockLook look, DockEdge edge, int thickness, int length)
    {
        var (w, h) = Size(edge, thickness, length);
        return DockPaint.Surface(gpu, w, h, c =>
        {
            c.Transform(Orient(edge, length));
            var brush = DockPaint.Solid(c.Dc, DockPaint.Color(look.Divider, look.Contrast ? 1 : FlashTokens.Dock.DividerOpacity));
            var line = DockPaint.Round(0, 0, thickness, length, thickness / 2f);
            c.Dc->FillRoundedRectangle(&line, (ID2D1Brush*)brush);
            DockGpu.Release(brush);
        });
    }

    /// <summary>The running mark: a dot, or for the app in front a short accent pill with a soft glow. Returns the
    /// surface and its canonical size (along, across) with the glow margin.</summary>
    public static (nint Surface, int Along, int Across) Indicator(DockGpu gpu, DockLook look, DockEdge edge, bool active, double scale)
    {
        var dot = Math.Max(2, ShellLayout.Px(FlashTokens.Dock.IndicatorSize, scale));
        var glow = active && !look.Contrast ? dot : 0;
        var along = (active ? ShellLayout.Px(FlashTokens.Dock.IndicatorActiveWidth, scale) : dot) + (2 * glow);
        var across = dot + (2 * glow);
        var (w, h) = Size(edge, along, across);
        var surface = DockPaint.Surface(gpu, w, h, c =>
        {
            c.Transform(Orient(edge, across));
            var color = active ? DockPaint.Color(look.Accent, 1) : DockPaint.Color(look.Dot, look.Contrast ? 1 : FlashTokens.Dock.RimOpacity + ((1 - FlashTokens.Dock.RimOpacity) / 2));
            var mark = DockPaint.Round(glow, glow, along - glow, across - glow, dot / 2f);
            if (glow > 0)
            {
                var markRect = mark;
                var shape = DockPaint.Record(c, () =>
                {
                    var b = DockPaint.Solid(c.Dc, color);
                    var r = markRect;
                    c.Dc->FillRoundedRectangle(&r, (ID2D1Brush*)b);
                    DockGpu.Release(b);
                });
                DockPaint.Shadow(c, (ID2D1Image*)shape, glow, DockPaint.WithAlpha(color, FlashTokens.Dock.IndicatorGlowOpacity), 0, 0);
                DockGpu.Release(shape);
            }
            var brush = DockPaint.Solid(c.Dc, color);
            c.Dc->FillRoundedRectangle(&mark, (ID2D1Brush*)brush);
            DockGpu.Release(brush);
        });
        return ((nint)surface, along, across);
    }

    /// <summary>An icon surface <paramref name="size"/> square plus <paramref name="margin"/> on every side for the
    /// halo: the app's pixels, or the drawn folder-stack or Recycle Bin glyph.</summary>
    public static IDCompositionSurface* Icon(DockGpu gpu, DockLook look, DockItem item, DockIconPixels? pixels, int size, int margin, double scale)
    {
        var total = size + (2 * margin);
        return DockPaint.Surface(gpu, total, total, c =>
        {
            if (item.Kind == DockItemKind.RecycleBin)
            {
                DockGlyphs.RecycleBin(gpu, c, look, margin, size, item.Full);
                return;
            }
            if (pixels is null)
            {
                if (item.Kind == DockItemKind.Stack)
                {
                    DockGlyphs.FolderStack(gpu, c, look, margin, size);
                }
                else
                {
                    DockGlyphs.Placeholder(c, look, margin, size);
                }
                return;
            }
            if (!look.Contrast && DockIconTone.NeedsHalo(DockIconTone.Of(pixels.Bgra), look.Dark))
            {
                var bitmap = DockPaint.Bitmap(c.Dc, pixels);
                // The halo is the icon's own silhouette, blurred in the colour that stands out from the pill.
                c.Transform(DockPaint.Matrix(size / (float)pixels.Width, 0, 0, size / (float)pixels.Height, margin, margin));
                DockPaint.Shadow(c, (ID2D1Image*)bitmap, ShellLayout.Px(FlashTokens.Dock.HaloSpread, scale) * pixels.Width / (float)size,
                    DockPaint.Color(look.Dark ? look.Highlight : look.Shadow, FlashTokens.Dock.HaloOpacity), 0, 0);
                c.Reset();
                DockGpu.Release(bitmap);
            }
            DockPaint.DrawPixels(c, pixels, margin, margin, size);
        });
    }
}
