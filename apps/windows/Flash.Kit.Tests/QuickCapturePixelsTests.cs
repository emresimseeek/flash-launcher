using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using static Flash.Kit.Tests.CaptureImages;

namespace Flash.Kit.Tests;

public sealed class QuickCapturePixelsTests
{
    [Fact]
    public void AnImageRejectsABufferOfTheWrongLength() =>
        Assert.ThrowsAny<ArgumentException>(() => new CaptureImage(2, 2, new byte[15]));

    [Fact]
    public void TheBlockFollowsTheScaleWithAFloor()
    {
        Assert.Equal(14, QuickCapturePixels.BlurBlockSize(2));
        Assert.Equal(21, QuickCapturePixels.BlurBlockSize(3));
        Assert.Equal(QuickCapturePixels.BlurMinBlockSize, QuickCapturePixels.BlurBlockSize(0.5));
    }

    [Fact]
    public void PixelateReplacesEachCellWithItsAverage()
    {
        var image = Solid(4, 2, 0, 0, 0);
        image.Pixels[0] = 10;
        image.Pixels[4] = 20;
        image.Pixels[16] = 30;
        image.Pixels[20] = 40;
        image.Pixels[8] = 200;
        QuickCapturePixels.Pixelate(image, image.Bounds, 2);
        Assert.Equal(25, At(image, 0, 0)[0]);
        Assert.Equal(25, At(image, 1, 1)[0]);
        Assert.Equal(50, At(image, 2, 0)[0]);
        Assert.Equal(50, At(image, 3, 1)[0]);
    }

    [Fact]
    public void PixelateLeavesPixelsOutsideTheAreaAndClipsAtTheEdge()
    {
        var image = Numbered(6, 1);
        QuickCapturePixels.Pixelate(image, new PixelRect(4, -3, 10, 10), 2);
        Assert.Equal(new byte[] { 0, 1, 2, 3, 4, 4 }, Enumerable.Range(0, 6).Select(x => At(image, x, 0)[0]));
    }

    [Fact]
    public void HighlightLaysTheInkOverWhiteAtTheMarkerOpacity()
    {
        var image = Solid(20, 20, 255, 255, 255);
        QuickCapturePixels.Highlight(image, new (double X, double Y)[] { (5, 10), (15, 10) }, 4, 0x3B8FF7);
        AssertNear(new[] { Over(255, 0xF7), Over(255, 0x8F), Over(255, 0x3B) }, At(image, 10, 10));
        Assert.Equal(255, At(image, 10, 10)[3]);
        Assert.Equal(new byte[] { 255, 255, 255, 255 }, At(image, 10, 2));
    }

    [Fact]
    public void HighlightShowsOnDarkContentAndNeverPaintsSolid()
    {
        // A multiply would leave black under any ink and turn black ink solid; source-over tints both.
        var dark = Solid(20, 20, 0, 0, 0);
        QuickCapturePixels.Highlight(dark, new (double X, double Y)[] { (10, 10) }, 6, 0xF5A524);
        AssertNear(new[] { Over(0, 0x24), Over(0, 0xA5), Over(0, 0xF5) }, At(dark, 10, 10));
        Assert.True(At(dark, 10, 10)[2] > 80, "amber shows on black");
        var champagneOnDark = Solid(20, 20, 30, 30, 30);
        QuickCapturePixels.Highlight(champagneOnDark, new (double X, double Y)[] { (10, 10) }, 6, 0xFFFFFF);
        AssertNear(new[] { Over(30, 255), Over(30, 255), Over(30, 255) }, At(champagneOnDark, 10, 10));
        var white = Solid(20, 20, 255, 255, 255);
        QuickCapturePixels.Highlight(white, new (double X, double Y)[] { (10, 10) }, 6, 0x000000);
        AssertNear(new[] { Over(255, 0), Over(255, 0), Over(255, 0) }, At(white, 10, 10));
        Assert.True(At(white, 10, 10)[0] > 150, "black ink stays see-through");
    }

    [Fact]
    public void ACrossingStrokeTintsEachPixelOnce()
    {
        var image = Solid(20, 20, 200, 200, 200);
        QuickCapturePixels.Highlight(image, new (double X, double Y)[] { (2, 10), (18, 10), (2, 10) }, 4, 0x808080);
        AssertNear(new[] { Over(200, 0x80) }, At(image, 10, 10)[..1]);
    }

    private static int Over(int under, int ink) =>
        (int)Math.Round((under * (1 - FlashTokens.QuickCapture.MarkerOpacity)) + (ink * FlashTokens.QuickCapture.MarkerOpacity));

    // Byte math rounds once per channel, so a channel may land one step from the real-number blend.
    private static void AssertNear(int[] expected, byte[] actual)
    {
        for (var c = 0; c < expected.Length; c++)
        {
            Assert.InRange(actual[c], expected[c] - 1, expected[c] + 1);
        }
    }

    [Fact]
    public void CompositeKeepsClearPixelsAndCoversOpaqueOnes()
    {
        var image = Solid(3, 1, 100, 100, 100);
        var layer = Solid(3, 1, 0, 0, 0, 0);
        // Opaque red at x=1, half-transparent premultiplied white at x=2.
        layer.Pixels[6] = 255;
        layer.Pixels[7] = 255;
        layer.Pixels[8] = 128;
        layer.Pixels[9] = 128;
        layer.Pixels[10] = 128;
        layer.Pixels[11] = 128;
        QuickCapturePixels.CompositeOver(image, layer);
        Assert.Equal(new byte[] { 100, 100, 100, 255 }, At(image, 0, 0));
        Assert.Equal(new byte[] { 0, 0, 255, 255 }, At(image, 1, 0));
        Assert.Equal(new byte[] { 178, 178, 178, 255 }, At(image, 2, 0));
    }

    [Fact]
    public void CompositeNeedsALayerOfTheSameSize() =>
        Assert.Throws<ArgumentException>(() => QuickCapturePixels.CompositeOver(Solid(2, 2, 0, 0, 0), Solid(1, 2, 0, 0, 0)));

    [Fact]
    public void CropCopiesTheRowsOfTheArea()
    {
        var crop = QuickCapturePixels.Crop(Numbered(4, 3), new PixelRect(1, 1, 2, 2));
        Assert.Equal(2, crop.Width);
        Assert.Equal(new byte[] { 5, 6, 9, 10 }, new[] { At(crop, 0, 0)[0], At(crop, 1, 0)[0], At(crop, 0, 1)[0], At(crop, 1, 1)[0] });
        Assert.Throws<ArgumentOutOfRangeException>(() => QuickCapturePixels.Crop(Numbered(4, 3), new PixelRect(3, 0, 2, 1)));
    }

    [Fact]
    public void DibHasTheHeaderAndBottomUpRows()
    {
        var dib = QuickCapturePixels.Dib(Numbered(2, 2));
        Assert.Equal(40, BitConverter.ToInt32(dib, 0));
        Assert.Equal(2, BitConverter.ToInt32(dib, 4));
        Assert.Equal(2, BitConverter.ToInt32(dib, 8));
        Assert.Equal(1, BitConverter.ToInt16(dib, 12));
        Assert.Equal(32, BitConverter.ToInt16(dib, 14));
        Assert.Equal(0, BitConverter.ToInt32(dib, 16));
        Assert.Equal(16, BitConverter.ToInt32(dib, 20));
        Assert.Equal(40 + 16, dib.Length);
        Assert.Equal(2, dib[40]);
        Assert.Equal(3, dib[44]);
        Assert.Equal(0, dib[48]);
    }

    [Fact]
    public void ResizeNearestStretchesAndKeepsTheSameSizeAsIs()
    {
        var source = Numbered(2, 1);
        Assert.Same(source, QuickCapturePixels.ResizeNearest(source, 2, 1));
        var wide = QuickCapturePixels.ResizeNearest(source, 4, 2);
        Assert.Equal(new byte[] { 0, 0, 1, 1 }, Enumerable.Range(0, 4).Select(x => At(wide, x, 1)[0]));
    }

    [Fact]
    public void MakeOpaqueSetsOnlyAlpha()
    {
        var image = Solid(2, 1, 1, 2, 3, 0);
        QuickCapturePixels.MakeOpaque(image);
        Assert.Equal(new byte[] { 1, 2, 3, 255, 1, 2, 3, 255 }, image.Pixels);
    }

    [Fact]
    public void MakeOpaqueCoversTheVectorRunAndTheTail()
    {
        // 37 pixels: whole vectors on every SIMD width, then a remainder the scalar tail takes.
        var image = Solid(37, 1, 9, 8, 7, 0);
        QuickCapturePixels.MakeOpaque(image);
        for (var i = 0; i < image.Pixels.Length; i += CaptureImage.BytesPerPixel)
        {
            Assert.Equal(new byte[] { 9, 8, 7, 255 }, image.Pixels[i..(i + CaptureImage.BytesPerPixel)]);
        }
    }
}

// Synthetic in-memory frames, so no test ever reads the real screen.
internal static class CaptureImages
{
    internal static CaptureImage Solid(int width, int height, byte b, byte g, byte r, byte a = 255)
    {
        var pixels = new byte[width * height * CaptureImage.BytesPerPixel];
        for (var i = 0; i < pixels.Length; i += CaptureImage.BytesPerPixel)
        {
            pixels[i] = b;
            pixels[i + 1] = g;
            pixels[i + 2] = r;
            pixels[i + 3] = a;
        }
        return new CaptureImage(width, height, pixels);
    }

    // Each pixel's blue channel holds its index, so a test can tell exactly which pixel landed where.
    internal static CaptureImage Numbered(int width, int height)
    {
        var image = Solid(width, height, 0, 0, 0);
        for (var i = 0; i < width * height; i++)
        {
            image.Pixels[i * CaptureImage.BytesPerPixel] = (byte)i;
        }
        return image;
    }

    internal static byte[] At(CaptureImage image, int x, int y)
    {
        var at = ((y * image.Width) + x) * CaptureImage.BytesPerPixel;
        return image.Pixels[at..(at + CaptureImage.BytesPerPixel)];
    }
}
