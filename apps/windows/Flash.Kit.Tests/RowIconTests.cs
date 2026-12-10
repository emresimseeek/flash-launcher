using System.Globalization;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// A row's semantic icon: read from the core's record, matched to a glyph by the Mac app's names, and
/// painted as the Mac app paints a dashboard card's or the hero's.
/// </summary>
public sealed partial class RowIconTests
{
    private static readonly BlockLayoutInfo _dashboard = new(BlockLayoutKind.Dashboard, 0, 0, 0, false);

    // Read from the Mac app's own table, so a name it adds fails here until this app maps it too.
    private static readonly string[] _macNames = MacSymbolNames();

    public static TheoryData<string> MacNames => new(_macNames);

    [Fact]
    public void TheIconNameIsReadFromTheImageReference()
    {
        var state = PluginRichUiState.From(_dashboard, [new(LayoutRecordKind.RowIcon, 0, 2, 0, "", "drop")]);

        Assert.Equal("drop", state.IconsByRow[2]);
    }

    [Fact]
    public void AnEmptyRecordGivesNoIcon()
    {
        var state = PluginRichUiState.From(_dashboard, [new(LayoutRecordKind.RowIcon, 0, 0, 0, "", "")]);

        Assert.Equal("", state.IconsByRow[0]);
        Assert.Null(RowIcons.ForCard(state, 0, null));
        Assert.Null(RowIcons.ForHero(state, 0, null));
    }

    [Fact]
    public void TheMacTableIsRead()
    {
        // The Mac table holds 77 names today; a parse that finds only part of it fails here.
        Assert.True(_macNames.Length >= 77, $"read {_macNames.Length} names");
        Assert.Contains("check", _macNames);
        Assert.Contains("pin", _macNames);
    }

    [Theory]
    [MemberData(nameof(MacNames))]
    public void EveryMacNameHasItsOwnGlyph(string name)
    {
        Assert.True(RowIcons.ByName.TryGetValue(name, out var glyph), $"{name} is not mapped");
        Assert.Single(glyph);
        // The icon font keeps its glyphs in the private use area.
        Assert.InRange(glyph[0], '\uE000', '\uF8FF');
    }

    [Fact]
    public void TheTableHoldsTheMacNamesAndNoOthers() =>
        Assert.Equal(_macNames.Order(StringComparer.Ordinal), RowIcons.ByName.Keys.Order(StringComparer.Ordinal));

    [Theory]
    [InlineData("check", "\uEC61")]
    [InlineData("warning", "\uF736")]
    [InlineData("drop", "\uEB42")]
    [InlineData("thermometer", "\uE9CA")]
    [InlineData("bookmark", "\uE7C1")]
    [InlineData("wind", "\uEBE6")]
    [InlineData("plus", "\uECC8")]
    public void ANameDrawsItsGlyph(string name, string glyph) => Assert.Equal(glyph, RowIcons.GlyphOf(name));

    [Theory]
    [InlineData("Drop", "drop")]
    [InlineData("DROP", "drop")]
    [InlineData("  drop ", "drop")]
    [InlineData("\tdrop\n", "drop")]
    [InlineData("INFO", "info")]
    [InlineData("PIN", "pin")]
    [InlineData(" Clear-Night ", "clear-night")]
    public void CaseAndSurroundingWhitespaceAreIgnoredInEveryLocale(string name, string lower)
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            // A Turkish lowercase turns the I of INFO and PIN into a dotless one, which no name holds.
            CultureInfo.CurrentCulture = new CultureInfo("tr-TR");
            Assert.Equal(RowIcons.ByName[lower], RowIcons.GlyphOf(name));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("\t\n")]
    public void AnEmptyNameHasNoGlyph(string? name) => Assert.Null(RowIcons.GlyphOf(name));

    [Theory]
    [InlineData("sparkles")]
    [InlineData("dr op")]
    [InlineData("checkmark.circle.fill")]
    public void AnUnknownNameDrawsTheFallback(string name) => Assert.Equal(RowIcons.Fallback, RowIcons.GlyphOf(name));

    [Fact]
    public void ARowWithoutAnIconRecordHasNoIcon()
    {
        var state = PluginRichUiState.From(_dashboard, [new(LayoutRecordKind.RowIcon, 0, 0, 0, "", "clock")]);

        Assert.Null(RowIcons.ForCard(state, 1, null));
        Assert.Null(RowIcons.ForHero(state, 1, null));
    }

    [Fact]
    public void ABlockWithoutRichStateHasNoIcon()
    {
        Assert.Null(RowIcons.ForCard(PluginRichUiState.Empty, 0, null));
        Assert.Null(RowIcons.ForHero(PluginRichUiState.Empty, 0, null));
    }

    [Fact]
    public void ARowWithAnUnknownNameDrawsTheFallback()
    {
        var state = PluginRichUiState.From(_dashboard, [new(LayoutRecordKind.RowIcon, 0, 0, 0, "", "sparkles")]);

        Assert.Equal(RowIcons.Fallback, RowIcons.ForCard(state, 0, null)?.Glyph);
        Assert.Equal(RowIcons.Fallback, RowIcons.ForHero(state, 0, null)?.Glyph);
    }

    [Fact]
    public void ACardTakesItsMetricsTone()
    {
        var state = Icon("upload", badgeTone: 4);

        var icon = RowIcons.ForCard(state, 0, Metric(MetricTone.Purple));

        Assert.Equal(new RowIcon(RowIcons.ByName["upload"], MetricTone.Purple), icon);
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
    }

    [Fact]
    public void ACardWithoutAMetricTakesItsFirstBadgesTone()
    {
        var icon = RowIcons.ForCard(Icon("clock", badgeTone: 4), 0, null);

        Assert.Equal(MetricTone.Danger, icon?.Tone);
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
    }

    [Fact]
    public void ACardWithoutAMetricOrBadgeTakesTheSecondaryTextColour()
    {
        var icon = RowIcons.ForCard(Icon("clock", badgeTone: null), 0, null);

        Assert.Null(icon?.Tone);
        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void ACardWithANeutralMetricTakesTheSecondaryTextColourOverItsBadge()
    {
        var icon = RowIcons.ForCard(Icon("clock", badgeTone: 4), 0, Metric(MetricTone.Neutral));

        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void ACardWithANeutralBadgeTakesTheSecondaryTextColour()
    {
        var icon = RowIcons.ForCard(Icon("clock", badgeTone: 0), 0, null);

        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void TheHeroPaintsANeutralMetricInItsTone()
    {
        var icon = RowIcons.ForHero(Icon("clock", badgeTone: 4), 0, Metric(MetricTone.Neutral));

        Assert.Equal(MetricTone.Neutral, icon?.Tone);
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
    }

    [Fact]
    public void TheHeroWithoutAMetricTakesTheSecondaryTextColourOverItsBadge()
    {
        var icon = RowIcons.ForHero(Icon("clock", badgeTone: 4), 0, null);

        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void ASelectedCardTakesTheSelectionColour()
    {
        Assert.Equal(RowIconInk.Selected, new RowIcon("\uE917", MetricTone.Danger).Ink(selected: true));
        Assert.Equal(RowIconInk.Selected, new RowIcon("\uE917", null).Ink(selected: true));
    }

    private static PluginMetric Metric(MetricTone tone) => new("42", tone, null, []);

    private static PluginRichUiState Icon(string name, uint? badgeTone)
    {
        var records = new List<LayoutRecord> { new(LayoutRecordKind.RowIcon, 0, 0, 0, "", name) };
        if (badgeTone is { } tone)
        {
            records.Add(new(LayoutRecordKind.Badge, tone, 0, 0, "Live", ""));
        }
        return PluginRichUiState.From(_dashboard, records);
    }

    // The case labels of the Mac app's semantic symbol table, its empty name left out.
    private static string[] MacSymbolNames([CallerFilePath] string self = "")
    {
        var path = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, "..", "..", "mac", "Flash", "Sources", "FlashKit", "Design", "RichUIMetrics.swift"));
        var lines = File.ReadAllLines(path);
        var start = Array.FindIndex(lines, l => l.Contains("enum RichUISymbols", StringComparison.Ordinal));
        Assert.True(start >= 0, "RichUISymbols not found");
        var names = new List<string>();
        for (var i = start + 1; i < lines.Length && !lines[i].Contains("default:", StringComparison.Ordinal); i++)
        {
            if (CaseLabels().Match(lines[i]) is { Success: true } labels)
            {
                names.AddRange(Quoted().Matches(labels.Groups[1].Value).Select(m => m.Groups[1].Value).Where(n => n.Length > 0));
            }
        }
        return [.. names];
    }

    [GeneratedRegex(@"^\s*case\s+(.*?):\s*(""|nil)")]
    private static partial Regex CaseLabels();

    [GeneratedRegex(@"""([^""]*)""")]
    private static partial Regex Quoted();
}
