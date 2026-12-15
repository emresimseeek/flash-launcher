using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

public sealed class LookTests
{
    [Fact]
    public void HighContrastRootBackgroundIsTheWindowBrush()
    {
        var settings = new FakeHighContrast();
        var shown = new List<bool>();
        var surface = new RootSurface(settings, shown.Add);
        // Before the acrylic's target connects nothing draws it, so the panel needs the brush.
        Assert.True(surface.ShowsWindowBrush);

        surface.SetBackdropActive(true);
        Assert.False(surface.ShowsWindowBrush);

        settings.Set(true);
        Assert.True(surface.ShowsWindowBrush);

        settings.Set(false);
        Assert.False(surface.ShowsWindowBrush);

        surface.SetBackdropActive(false);
        Assert.True(surface.ShowsWindowBrush);
        Assert.Equal([true, false, true, false, true], shown);
    }

    [Fact]
    public void TokenColorConvertsThemedColors()
    {
        foreach (var role in new[] { FlashTokens.Color.Bg.Window, FlashTokens.Color.Text.Primary, FlashTokens.Color.Fill.Selected })
        {
            AssertConverts(role.Light, TokenColor.For(role, dark: false));
            AssertConverts(role.Dark, TokenColor.For(role, dark: true));
        }
    }

    [Fact]
    public void SpaceBlackMatteTokensMatchPalette()
    {
        Assert.Equal(0x0B0B0Bu, FlashTokens.Color.Bg.Window.Dark);
        Assert.Equal(0x0A0A0Au, FlashTokens.Color.Bg.Sidebar.Dark);
        Assert.Equal(0x0C0C0Cu, FlashTokens.Color.Bg.Elevated.Dark);
        Assert.Equal(0x0F0F0Fu, FlashTokens.Color.Bg.Card.Dark);
        Assert.Equal(0x1D1D1Du, FlashTokens.Color.Fill.Selected.Dark);
        Assert.Equal(0x2D2D2Du, FlashTokens.Color.Fill.Keycap.Dark);
        Assert.Equal(0xD6CFC2u, FlashTokens.Color.Accent.Fill.Dark);
        Assert.Equal(0x060606u, FlashTokens.Color.Accent.OnFill.Dark);
        Assert.Equal(0xE5DEC9u, FlashTokens.Color.Accent.Text.Dark);
        Assert.Equal(0xEBE1CDu, FlashTokens.Color.Chrome.Sheen.Dark);
        Assert.Equal(0xF5EFE4u, FlashTokens.Color.Chrome.BeamGlint.Dark);
        Assert.Equal(0xFAF7F0u, FlashTokens.Color.Bg.Window.Light);
        Assert.Equal(0x264B8Cu, FlashTokens.Color.Accent.Fill.Light);
        Assert.Equal(0xFAF7F0u, FlashTokens.Color.Accent.OnFill.Light);
        Assert.Equal(0xC2BAABu, FlashTokens.Color.Accent.FillPressed.Dark);
        Assert.Equal(0xD6CFC2u, FlashTokens.Color.Chrome.BeamAccent.Dark);
    }

    private static void AssertConverts(uint rgb, Windows.UI.Color color)
    {
        Assert.Equal(byte.MaxValue, color.A);
        Assert.Equal((rgb >> 16) & 0xFF, color.R);
        Assert.Equal((rgb >> 8) & 0xFF, color.G);
        Assert.Equal(rgb & 0xFF, color.B);
    }

    private sealed class FakeHighContrast : IHighContrastSettings
    {
        public bool HighContrast { get; private set; }

        public event EventHandler? Changed;

        public void Set(bool on)
        {
            HighContrast = on;
            Changed?.Invoke(this, EventArgs.Empty);
        }
    }
}
