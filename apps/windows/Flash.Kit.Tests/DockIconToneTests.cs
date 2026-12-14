using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The contrast halo's choice and the premultiplication of shell icon pixels.</summary>
public sealed class DockIconToneTests
{
    private static byte[] Fill(int pixels, byte b, byte g, byte r, byte a)
    {
        var bytes = new byte[pixels * 4];
        for (var i = 0; i < bytes.Length; i += 4)
        {
            bytes[i] = b;
            bytes[i + 1] = g;
            bytes[i + 2] = r;
            bytes[i + 3] = a;
        }
        return bytes;
    }

    [Fact]
    public void ADarkGreyGlyphIsDarkAndALightOneIsLight()
    {
        Assert.Equal(DockIconToneKind.Dark, DockIconTone.Of(Fill(16, 20, 20, 24, 255)));
        Assert.Equal(DockIconToneKind.Light, DockIconTone.Of(Fill(16, 240, 240, 236, 255)));
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(Fill(16, 128, 128, 128, 255)));
    }

    [Fact]
    public void AColouredIconNeverGetsAHalo()
    {
        var chrome = Fill(16, 55, 68, 219, 255);
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(chrome));
        Assert.False(DockIconTone.NeedsHalo(DockIconTone.Of(chrome), darkPill: true));
        Assert.False(DockIconTone.NeedsHalo(DockIconTone.Of(chrome), darkPill: false));
    }

    [Fact]
    public void PremultipliedDarkPixelsAreJudgedByTheirStraightColour()
    {
        // White at half coverage stores 128 per channel premultiplied; it is still a light glyph.
        Assert.Equal(DockIconToneKind.Light, DockIconTone.Of(Fill(16, 128, 128, 128, 128)));
    }

    [Fact]
    public void TransparentAndFaintPixelsDoNotCount()
    {
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(Fill(16, 0, 0, 0, 0)));
        var faint = Fill(16, 10, 10, 10, 40);
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(faint));
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of([]));
    }

    [Fact]
    public void AMostlyGreyGlyphWithAColouredAccentIsStillColour()
    {
        var mixed = Fill(10, 20, 20, 20, 255);
        for (var i = 0; i < 8; i += 4)
        {
            mixed[i] = 30;
            mixed[i + 1] = 30;
            mixed[i + 2] = 230;
        }
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(mixed));
    }

    [Theory]
    [InlineData(DockIconToneKind.Dark, true, true)]
    [InlineData(DockIconToneKind.Dark, false, false)]
    [InlineData(DockIconToneKind.Light, true, false)]
    [InlineData(DockIconToneKind.Light, false, true)]
    [InlineData(DockIconToneKind.Color, true, false)]
    public void AHaloOnlyBacksAGlyphOfThePillsOwnTone(DockIconToneKind tone, bool darkPill, bool halo) =>
        Assert.Equal(halo, DockIconTone.NeedsHalo(tone, darkPill));

    [Fact]
    public void StraightPixelsArePremultipliedAndPremultipliedOnesLeftAlone()
    {
        var straight = new byte[] { 200, 100, 50, 128, 0, 0, 0, 0 };
        Assert.True(DockIconTone.Premultiply(straight));
        Assert.Equal(new byte[] { 100, 50, 25, 128, 0, 0, 0, 0 }, straight);
        var already = new byte[] { 100, 50, 25, 128, 255, 255, 255, 255 };
        Assert.False(DockIconTone.Premultiply(already));
        Assert.Equal(new byte[] { 100, 50, 25, 128, 255, 255, 255, 255 }, already);
    }

    [Fact]
    public void AGdiBitmapWithNoAlphaChannelBecomesOpaqueInsteadOfErased()
    {
        // A classic DIB: colour everywhere, alpha zero everywhere (a terminal's dark tile with a light prompt).
        var dib = new byte[] { 12, 12, 12, 0, 240, 240, 240, 0, 0, 0, 0, 0 };
        Assert.True(DockIconTone.Premultiply(dib));
        Assert.Equal(new byte[] { 12, 12, 12, 255, 240, 240, 240, 255, 0, 0, 0, 255 }, dib);
    }

    [Fact]
    public void AFullyTransparentBitmapStaysTransparent()
    {
        var empty = new byte[16];
        Assert.False(DockIconTone.Premultiply(empty));
        Assert.All(empty, b => Assert.Equal(0, b));
    }

    [Fact]
    public void StraightAlphaWithSomeTransparentColourPixelsStillPremultiplies()
    {
        // Real alpha exists, so a coloured pixel at alpha 0 is a straight-alpha leftover and is cleared.
        var straight = new byte[] { 200, 100, 50, 255, 90, 90, 90, 0 };
        Assert.True(DockIconTone.Premultiply(straight));
        Assert.Equal(new byte[] { 200, 100, 50, 255, 0, 0, 0, 0 }, straight);
    }

    [Fact]
    public void ADarkColouredIconGetsASoftLiftOnADarkPillOnly()
    {
        // Dark blue-grey, clearly coloured, very low luminance: a terminal or dark brand tile.
        var dim = Fill(16, 70, 30, 10, 255);
        Assert.Equal(DockIconToneKind.Color, DockIconTone.Of(dim));
        Assert.Equal(DockIconHalo.Soft, DockIconTone.Halo(dim, darkPill: true));
        Assert.Equal(DockIconHalo.None, DockIconTone.Halo(dim, darkPill: false));
        Assert.Equal(DockIconHalo.Strong, DockIconTone.Halo(Fill(16, 20, 20, 24, 255), darkPill: true));
        Assert.Equal(DockIconHalo.None, DockIconTone.Halo(Fill(16, 55, 68, 219, 255), darkPill: true));
        Assert.Null(DockIconTone.MeanLuma(Fill(4, 0, 0, 0, 0)));
    }
}
