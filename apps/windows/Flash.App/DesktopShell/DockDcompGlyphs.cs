using Flash.Design;
using Flash.Kit.DesktopShell;
using Windows.Win32.Graphics.Direct2D;
using Windows.Win32.Graphics.Direct2D.Common;
using Windows.Win32.Graphics.DirectWrite;

namespace Flash.App.DesktopShell;

/// <summary>
/// The dock's drawn glyphs and its name pill. The folder stack and the Recycle Bin are vector shapes in proportions
/// of the icon square (the shapes themselves, like the Flash mark's path data), coloured from the look's tokens;
/// the name pill is DirectWrite text (the system UI font, medium, grayscale antialiasing) on a dark frosted pill.
/// Pages: IDWriteFactory::CreateTextFormat, IDWriteFactory::CreateTextLayout, IDWriteTextLayout::GetMetrics,
/// IDWriteTextFormat::SetTrimming with CreateEllipsisTrimmingSign.
/// </summary>
internal static unsafe class DockGlyphs
{
    /// <summary>A stack of folders: a back folder with its tab, two sheets of paper peeking out, a lighter front.</summary>
    public static void FolderStack(DockGpu gpu, DockCanvas c, DockLook look, float at, float size)
    {
        var dc = c.Dc;
        float X(float f) => at + (f * size);
        var back = DockPaint.Mix(look.Folder, look.Shadow, look.Contrast ? 0 : FlashTokens.Dock.FolderBackShade, 1);
        var front0 = DockPaint.Mix(look.Folder, look.Highlight, look.Contrast ? 0 : FlashTokens.Dock.FolderFrontLift, 1);
        var front1 = DockPaint.Color(look.Folder, 1);
        var radius = size * CornerShare;
        // Back folder with its tab.
        ReadOnlySpan<D2D_POINT_2F> tab =
        [
            DockPaint.Point(X(0.1f), X(0.22f)), DockPaint.Point(X(0.4f), X(0.22f)), DockPaint.Point(X(0.47f), X(0.3f)),
            DockPaint.Point(X(0.9f), X(0.3f)), DockPaint.Point(X(0.9f), X(0.5f)), DockPaint.Point(X(0.1f), X(0.5f)),
        ];
        Fill(gpu, dc, tab, back);
        var body = DockPaint.Round(X(0.1f), X(0.27f), X(0.9f), X(0.82f), radius);
        var backBrush = DockPaint.Solid(dc, back);
        dc->FillRoundedRectangle(&body, (ID2D1Brush*)backBrush);
        DockGpu.Release(backBrush);
        // Two sheets, slightly staggered, so it reads as a stack of contents.
        var paper = DockPaint.Solid(dc, DockPaint.Color(look.Paper, 1));
        var line = DockPaint.Solid(dc, DockPaint.Color(look.Glyph, look.Contrast ? 1 : FlashTokens.Dock.PaperLineOpacity));
        var sheet1 = DockPaint.Round(X(0.17f), X(0.33f), X(0.8f), X(0.7f), radius / 2);
        var sheet2 = DockPaint.Round(X(0.22f), X(0.38f), X(0.85f), X(0.72f), radius / 2);
        dc->FillRoundedRectangle(&sheet1, (ID2D1Brush*)paper);
        dc->FillRoundedRectangle(&sheet2, (ID2D1Brush*)paper);
        for (var i = 0; i < 2; i++)
        {
            var y = X(0.45f + (i * 0.06f));
            dc->DrawLine(DockPaint.Point(X(0.3f), y), DockPaint.Point(X(0.72f), y), (ID2D1Brush*)line, Math.Max(1f, size / LineDivisor), null);
        }
        DockGpu.Release(line);
        DockGpu.Release(paper);
        // The front flap, lighter at the top.
        ReadOnlySpan<D2D1_GRADIENT_STOP> stops = [DockPaint.Stop(0, front0), DockPaint.Stop(1, front1)];
        var gradient = DockPaint.Linear(dc, DockPaint.Point(0, X(0.48f)), DockPaint.Point(0, X(0.86f)), stops);
        var front = DockPaint.Round(X(0.08f), X(0.48f), X(0.92f), X(0.86f), radius);
        dc->FillRoundedRectangle(&front, (ID2D1Brush*)gradient);
        DockGpu.Release(gradient);
        var edge = DockPaint.Solid(dc, DockPaint.Color(look.Highlight, look.Contrast ? 0 : FlashTokens.Dock.FlapEdgeOpacity));
        dc->DrawLine(DockPaint.Point(X(0.12f), X(0.5f)), DockPaint.Point(X(0.88f), X(0.5f)), (ID2D1Brush*)edge, Math.Max(1f, size / LineDivisor), null);
        DockGpu.Release(edge);
    }

    /// <summary>The Recycle Bin: a glass bin with ribs and a lid; when full, crumpled paper shows over the rim.</summary>
    public static void RecycleBin(DockGpu gpu, DockCanvas c, DockLook look, float at, float size, bool full)
    {
        var dc = c.Dc;
        float X(float f) => at + (f * size);
        var stroke = Math.Max(1f, size / StrokeDivisor);
        if (full)
        {
            var paper = DockPaint.Color(look.Paper, 1);
            ReadOnlySpan<D2D_POINT_2F> crumple1 =
            [
                DockPaint.Point(X(0.3f), X(0.34f)), DockPaint.Point(X(0.36f), X(0.16f)), DockPaint.Point(X(0.5f), X(0.22f)),
                DockPaint.Point(X(0.56f), X(0.34f)),
            ];
            ReadOnlySpan<D2D_POINT_2F> crumple2 =
            [
                DockPaint.Point(X(0.46f), X(0.34f)), DockPaint.Point(X(0.55f), X(0.13f)), DockPaint.Point(X(0.7f), X(0.2f)),
                DockPaint.Point(X(0.72f), X(0.34f)),
            ];
            Fill(gpu, dc, crumple1, paper);
            Fill(gpu, dc, crumple2, DockPaint.Mix(look.Paper, look.Glyph, FlashTokens.Dock.PaperShade, 1));
        }
        // The bin: a slightly tapered glass body.
        ReadOnlySpan<D2D_POINT_2F> body =
        [
            DockPaint.Point(X(0.24f), X(0.33f)), DockPaint.Point(X(0.76f), X(0.33f)), DockPaint.Point(X(0.7f), X(0.88f)),
            DockPaint.Point(X(0.3f), X(0.88f)),
        ];
        Fill(gpu, dc, body, DockPaint.Color(look.Highlight, look.Contrast ? 0 : look.Dark ? FlashTokens.Dock.BinGlassOpacity : FlashTokens.Dock.BinGlassOpacityLight));
        var outline = DockPaint.Polygon(gpu, body);
        var pen = DockPaint.Solid(dc, DockPaint.Color(look.Glyph, 1));
        dc->DrawGeometry((ID2D1Geometry*)outline, (ID2D1Brush*)pen, stroke, null);
        DockGpu.Release(outline);
        for (var i = 0; i < 3; i++)
        {
            var x = 0.4f + (i * 0.1f);
            dc->DrawLine(DockPaint.Point(X(x), X(0.42f)), DockPaint.Point(X(x - ((x - 0.5f) * 0.12f)), X(0.8f)), (ID2D1Brush*)pen, stroke, null);
        }
        // The lid and its handle.
        var lid = DockPaint.Round(X(0.18f), X(0.27f), X(0.82f), X(0.33f), stroke);
        dc->FillRoundedRectangle(&lid, (ID2D1Brush*)pen);
        var handle = DockPaint.Round(X(0.42f), X(0.22f), X(0.58f), X(0.28f), stroke);
        dc->DrawRoundedRectangle(&handle, (ID2D1Brush*)pen, stroke, null);
        DockGpu.Release(pen);
    }

    /// <summary>A neutral rounded tile while an app's own icon is still loading or has none.</summary>
    public static void Placeholder(DockCanvas c, DockLook look, float at, float size)
    {
        var tile = DockPaint.Round(at + (size * 0.08f), at + (size * 0.08f), at + (size * 0.92f), at + (size * 0.92f), size * CornerShare * 2);
        var brush = DockPaint.Solid(c.Dc, DockPaint.Color(look.Glyph, look.Contrast ? 1 : FlashTokens.Dock.PlaceholderOpacity));
        c.Dc->FillRoundedRectangle(&tile, (ID2D1Brush*)brush);
        DockGpu.Release(brush);
    }

    /// <summary>The name pill: <paramref name="text"/> centred on a dark frosted pill. Returns the surface and its
    /// size in pixels.</summary>
    public static (nint Surface, int Width, int Height) Tooltip(DockGpu gpu, DockLook look, string text, double scale)
    {
        var height = ShellLayout.Px(FlashTokens.Dock.TooltipHeight, scale);
        var pad = ShellLayout.Px(FlashTokens.Dock.TooltipPadding, scale);
        var maxWidth = ShellLayout.Px(FlashTokens.Dock.TooltipMaxWidth, scale);
        IDWriteTextFormat* format = null;
        IDWriteTextLayout* layout = null;
        IDWriteInlineObject* ellipsis = null;
        try
        {
            fixed (char* family = FlashTokens.Font.Family.Ui[0])
            fixed (char* locale = string.Empty)
            {
                gpu.Text->CreateTextFormat(family, null, (DWRITE_FONT_WEIGHT)FlashTokens.Font.Weight.Medium, DWRITE_FONT_STYLE.DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH.DWRITE_FONT_STRETCH_NORMAL, (float)(FlashTokens.Font.Size.Footer * scale), locale, &format).ThrowOnFailure();
            }
            format->SetWordWrapping(DWRITE_WORD_WRAPPING.DWRITE_WORD_WRAPPING_NO_WRAP).ThrowOnFailure();
            format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT.DWRITE_PARAGRAPH_ALIGNMENT_CENTER).ThrowOnFailure();
            gpu.Text->CreateEllipsisTrimmingSign(format, &ellipsis).ThrowOnFailure();
            var trimming = new DWRITE_TRIMMING { granularity = DWRITE_TRIMMING_GRANULARITY.DWRITE_TRIMMING_GRANULARITY_CHARACTER };
            format->SetTrimming(&trimming, ellipsis).ThrowOnFailure();
            fixed (char* chars = text)
            {
                gpu.Text->CreateTextLayout(chars, (uint)text.Length, format, maxWidth - (2 * pad), height, &layout).ThrowOnFailure();
            }
            DWRITE_TEXT_METRICS metrics;
            layout->GetMetrics(&metrics).ThrowOnFailure();
            var textWidth = (float)Math.Ceiling(metrics.width);
            var width = Math.Min(maxWidth, (int)textWidth + (2 * pad));
            var textLayout = layout;
            var surface = DockPaint.Surface(gpu, width, height, c =>
            {
                var pill = DockPaint.Round(0.5f, 0.5f, width - 0.5f, height - 0.5f, height / 2f);
                var bg = DockPaint.Solid(c.Dc, DockPaint.Color(look.TipBg, look.Contrast ? 1 : FlashTokens.Dock.TooltipOpacity));
                c.Dc->FillRoundedRectangle(&pill, (ID2D1Brush*)bg);
                DockGpu.Release(bg);
                var rim = DockPaint.Solid(c.Dc, DockPaint.Color(look.TipRim, 1));
                c.Dc->DrawRoundedRectangle(&pill, (ID2D1Brush*)rim, 1f, null);
                DockGpu.Release(rim);
                var ink = DockPaint.Solid(c.Dc, DockPaint.Color(look.TipText, 1));
                var origin = DockPaint.Point((width - textWidth) / 2f, 0);
                c.Dc->DrawTextLayout(origin, textLayout, (ID2D1Brush*)ink, D2D1_DRAW_TEXT_OPTIONS.D2D1_DRAW_TEXT_OPTIONS_NONE);
                DockGpu.Release(ink);
            });
            return ((nint)surface, width, height);
        }
        finally
        {
            DockGpu.Release(layout);
            DockGpu.Release(ellipsis);
            DockGpu.Release(format);
        }
    }

    private static void Fill(DockGpu gpu, ID2D1DeviceContext* dc, ReadOnlySpan<D2D_POINT_2F> points, D2D1_COLOR_F color)
    {
        var path = DockPaint.Polygon(gpu, points);
        var brush = DockPaint.Solid(dc, color);
        dc->FillGeometry((ID2D1Geometry*)path, (ID2D1Brush*)brush, null);
        DockGpu.Release(brush);
        DockGpu.Release(path);
    }

    // The glyphs' own proportions, part of their shapes like the Flash mark's path data.
    private const float CornerShare = 0.06f;
    private const float LineDivisor = 48f;
    private const float StrokeDivisor = 22f;
}
