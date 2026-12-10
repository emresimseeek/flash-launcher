namespace Flash.Kit.QuickCapture;

/// <summary>
/// Turns the frozen frame and the annotations into image pixels: the preview the overlay shows under its
/// vector shapes, and the exported image. Both go through <see cref="Compose"/>, so what is exported is what
/// was on screen.
/// </summary>
public static class QuickCaptureRaster
{
    /// <summary>
    /// A copy of <paramref name="frozen"/> with every raster mark (redaction boxes and highlights) of
    /// <paramref name="marks"/> drawn in order. A box reaching past the selection is pixelated there too;
    /// the export crops that part away.
    /// </summary>
    public static CaptureImage Compose(CaptureImage frozen, QuickCaptureScreen screen, IEnumerable<QuickCaptureAnnotation> marks)
    {
        var image = frozen.Clone();
        var block = QuickCapturePixels.BlurBlockSize(screen.Scale);
        foreach (var mark in marks)
        {
            switch (mark.Mark)
            {
                case QuickCaptureMark.Blur:
                    QuickCapturePixels.Pixelate(image, screen.Covering(mark.Box, image.Bounds), block);
                    break;
                case QuickCaptureMark.Marker:
                    var points = mark.Points.Select(p => (p.X * screen.Scale, p.Y * screen.Scale)).ToArray();
                    var width = mark.Style.Thickness * QuickCapturePixels.MarkerWidthPerThickness * screen.Scale;
                    QuickCapturePixels.Highlight(image, points, width, QuickCaptureInks.Rgb(mark.Style.Ink));
                    break;
                default:
                    break;
            }
        }
        return image;
    }

    /// <summary>
    /// The exported image: the selection's pixels of the composed frame with <paramref name="vectorLayer"/>
    /// (the rendered shapes and text, premultiplied, any size) drawn over them, or the bare crop when there is
    /// no layer. Null when there is no selection.
    /// </summary>
    public static CaptureImage? Export(CaptureImage composed, QuickCaptureScreen screen, CaptureRect? selection, CaptureImage? vectorLayer)
    {
        if (selection is not { } rect)
        {
            return null;
        }
        var area = screen.ToImage(rect);
        var crop = QuickCapturePixels.Crop(composed, area);
        if (vectorLayer is not null)
        {
            var layer = QuickCapturePixels.ResizeNearest(vectorLayer, composed.Width, composed.Height);
            QuickCapturePixels.CompositeOver(crop, QuickCapturePixels.Crop(layer, area));
        }
        return crop;
    }
}
