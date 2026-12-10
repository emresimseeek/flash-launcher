using System.Globalization;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Plugins;
using P = Flash.Design.FlashTokens.Color.Visual;

namespace Flash.Kit.Tests;

/// <summary>
/// How each part of a visual dashboard, a list row's badge chips and an empty view tint a row's icon, each by
/// the Mac app's rule for that part.
/// </summary>
public sealed partial class VisualIconTests
{
    private static readonly BlockLayoutInfo _dashboard = new(BlockLayoutKind.Dashboard, 0, 0, 0, false);
    private static readonly VisualTheme _light = new(Dark: false, HighContrast: false);
    private static readonly VisualTheme _dark = new(Dark: true, HighContrast: false);
    private static readonly VisualTheme _contrast = new(Dark: false, HighContrast: true);

    // Read from the Mac app's own colour table, so a name it colours fails here until this app colours it too.
    private static readonly string[] _macColoured = MacColouredNames();

    public static TheoryData<string> MacColoured => new(_macColoured);

    [Fact]
    public void TheMacColourTableIsRead()
    {
        // The Mac table colours 22 names today; a parse that finds only part of it fails here.
        Assert.True(_macColoured.Length >= 22, $"read {_macColoured.Length} names");
        Assert.Contains("sun", _macColoured);
        Assert.Contains("upload", _macColoured);
    }

    [Theory]
    [MemberData(nameof(MacColoured))]
    public void EveryNameTheMacColoursHasAColour(string name) => Assert.NotNull(VisualIcons.PaletteOf(name));

    [Fact]
    public void OnlyTheNamesTheMacColoursHaveAColour()
    {
        var coloured = RowIcons.ByName.Keys.Where(n => VisualIcons.PaletteOf(n) is not null);

        Assert.Equal(_macColoured.Order(StringComparer.Ordinal), coloured.Order(StringComparer.Ordinal));
    }

    public static TheoryData<string, string> NamedColours => new()
    {
        { "sun", "yellow" },
        { "thunder", "yellow" },
        { "uv", "yellow" },
        { "clear-night", "indigo" },
        { "cloudy", "silver" },
        { "fog", "silver" },
        { "rain", "sky" },
        { "humidity", "sky" },
        { "snow", "sky" },
        { "download", "cyan" },
        { "upload", "violet" },
    };

    [Theory]
    [MemberData(nameof(NamedColours))]
    public void ANameTakesItsMacColour(string name, string colour)
    {
        ThemedColor expected = colour switch
        {
            "yellow" => P.SunGold,
            "indigo" => P.NightIndigo,
            "silver" => P.CloudSilver,
            "sky" => P.RainSkyBlue,
            "cyan" => P.DownloadCyan,
            _ => P.UploadViolet,
        };

        Assert.Equal(expected, VisualIcons.PaletteOf(name));
    }

    [Theory]
    [InlineData(" SUN ")]
    [InlineData("Sun")]
    public void AColourIsMatchedWithoutCaseOrWhitespace(string name) => Assert.Equal(P.SunGold, VisualIcons.PaletteOf(name));

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("clock")]
    [InlineData("sparkles")]
    public void AnyOtherNameHasNoColour(string? name) => Assert.Null(VisualIcons.PaletteOf(name));

    [Fact]
    public void ACardHeaderPaintsAColouredNameInThePanelsTheme()
    {
        var state = Icon("rain");

        Assert.Equal(P.RainSkyBlue.Light, VisualIcons.ForCardHeader(state, 0, _light)?.Rgb);
        Assert.Equal(P.RainSkyBlue.Dark, VisualIcons.ForCardHeader(state, 0, _dark)?.Rgb);
        Assert.Equal(RowIconInk.Painted, VisualIcons.ForCardHeader(state, 0, _dark)?.Ink(selected: false));
    }

    [Fact]
    public void ACardHeaderPaintsAnyOtherNameInTheSecondaryTextColour()
    {
        var icon = VisualIcons.ForCardHeader(Icon("clock"), 0, _dark);

        Assert.Equal(new RowIcon(RowIcons.ByName["clock"], null), icon);
        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void ASelectedCardHeaderTakesTheSelectionColour() =>
        Assert.Equal(RowIconInk.Selected, VisualIcons.ForCardHeader(Icon("sun"), 0, _dark)?.Ink(selected: true));

    [Fact]
    public void HighContrastDropsTheNamedColour()
    {
        var icon = VisualIcons.ForCardHeader(Icon("sun"), 0, _contrast);

        Assert.Null(icon?.Rgb);
        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void ARowWithoutAnIconHasNoCardHeaderIcon() => Assert.Null(VisualIcons.ForCardHeader(Icon("sun"), 1, _dark));

    [Fact]
    public void ARangeRowPaintsAnyOtherNameGold()
    {
        var icon = VisualIcons.ForRange(Icon("star"), 0, _dark);

        Assert.Equal(P.SunGold.Dark, icon?.Rgb);
        Assert.Equal(RowIconInk.Painted, icon?.Ink(selected: false));
    }

    [Fact]
    public void ARangeRowPaintsAColouredNameInItsColour() =>
        Assert.Equal(P.CloudSilver.Light, VisualIcons.ForRange(Icon("cloudy"), 0, _light)?.Rgb);

    [Fact]
    public void ARangeRowInHighContrastTakesTheSecondaryTextColour() =>
        Assert.Equal(RowIconInk.Secondary, VisualIcons.ForRange(Icon("star"), 0, _contrast)?.Ink(selected: false));

    [Fact]
    public void ARangeRowWithoutAnIconHasNone() => Assert.Null(VisualIcons.ForRange(Icon(""), 0, _dark));

    [Fact]
    public void AStripTilePaintsAColouredNameAndKeepsItsTone()
    {
        var icon = VisualIcons.ForStrip(new PluginStripItem("Now", "21°", "sun", 4), _dark);

        Assert.Equal(P.SunGold.Dark, icon?.Rgb);
        Assert.Equal(MetricTone.Danger, icon?.Tone);
        Assert.Equal(RowIconInk.Painted, icon?.Ink(selected: false));
    }

    [Fact]
    public void AStripTilePaintsAnyOtherNameInItsToneNeutralIncluded()
    {
        var icon = VisualIcons.ForStrip(new PluginStripItem("Now", "21°", "clock", 0), _dark);

        Assert.Null(icon?.Rgb);
        Assert.Equal(MetricTone.Neutral, icon?.Tone);
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
    }

    [Fact]
    public void AStripTileIsAWellSoASelectedCardLeavesItsIcon()
    {
        Assert.Equal(RowIconInk.Tone, VisualIcons.ForStrip(new PluginStripItem("Now", "21°", "clock", 2), _dark)?.Ink(selected: true));
        Assert.Equal(RowIconInk.Painted, VisualIcons.ForStrip(new PluginStripItem("Now", "21°", "sun", 2), _dark)?.Ink(selected: true));
    }

    [Fact]
    public void AStripTileWithoutAnIconHasNone() => Assert.Null(VisualIcons.ForStrip(new PluginStripItem("Now", "21°", "", 2), _dark));

    [Fact]
    public void APlainRowTakesItsFirstBadgesTone()
    {
        var icon = VisualIcons.ForSecondary(Icon("clock", badgeTone: 2), 0, _dark);

        Assert.Equal(MetricTone.Success, icon?.Tone);
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
    }

    [Fact]
    public void APlainRowWithANeutralBadgeTakesTheSecondaryTextColour() =>
        Assert.Equal(RowIconInk.Secondary, VisualIcons.ForSecondary(Icon("clock", badgeTone: 0), 0, _dark)?.Ink(selected: false));

    [Fact]
    public void APlainRowsIconBoxKeepsItsToneWhenSelected() =>
        Assert.Equal(RowIconInk.Tone, VisualIcons.ForSecondary(Icon("clock", badgeTone: 2), 0, _dark)?.Ink(selected: true));

    [Fact]
    public void APlainRowInHighContrastFollowsTheSelection() =>
        Assert.Equal(RowIconInk.Selected, VisualIcons.ForSecondary(Icon("clock", badgeTone: 2), 0, _contrast)?.Ink(selected: true));

    [Fact]
    public void AHeroUnderABackdropWithoutALineIsAtmospheric()
    {
        var visuals = Icon("sun", backdrop: true).Visuals;

        Assert.True(VisualIcons.IsAtmosphericHero(visuals, null));
        Assert.True(VisualIcons.IsAtmosphericHero(visuals, Metric([])));
        Assert.False(VisualIcons.IsAtmosphericHero(visuals, Metric([10, 20])));
        Assert.False(VisualIcons.IsAtmosphericHero(Icon("sun").Visuals, null));
    }

    [Fact]
    public void TheAtmosphericHeroPaintsAColouredNameInItsColour()
    {
        var icon = VisualIcons.ForDashboardHero(Icon("clear-night", backdrop: true), 0, Metric([]), _dark);

        Assert.Equal(P.NightIndigo.Dark, icon?.Rgb);
        Assert.Equal(RowIconInk.Painted, icon?.Ink(selected: false));
    }

    [Fact]
    public void TheAtmosphericHeroPaintsAnyOtherNameInThePrimaryTextColour()
    {
        var icon = VisualIcons.ForDashboardHero(Icon("clock", backdrop: true), 0, Metric([]), _dark);

        Assert.Null(icon?.Tone);
        Assert.Equal(RowIconInk.Primary, icon?.Ink(selected: false));
        Assert.Equal(RowIconInk.Selected, icon?.Ink(selected: true));
    }

    [Fact]
    public void TheBannerHeroKeepsItsMetricsTone()
    {
        var state = Icon("sun", backdrop: false);
        var metric = Metric([]);

        Assert.Equal(RowIcons.ForHero(state, 0, metric), VisualIcons.ForDashboardHero(state, 0, metric, _dark));
    }

    [Fact]
    public void AnEmptyViewDrawsItsIconInTheSecondaryTextColour()
    {
        var icon = RowIcons.ForEmptyState(new PluginEmptyState("No results", "", "search"));

        Assert.Equal(new RowIcon(RowIcons.ByName["search"], null), icon);
        Assert.Equal(RowIconInk.Secondary, icon?.Ink(selected: false));
    }

    [Fact]
    public void AnEmptyViewWithAnUnknownNameDrawsTheFallback() =>
        Assert.Equal(RowIcons.Fallback, RowIcons.ForEmptyState(new PluginEmptyState("None", "", "sparkles"))?.Glyph);

    [Fact]
    public void AnEmptyViewWithoutAnIconHasNone()
    {
        Assert.Null(RowIcons.ForEmptyState(new PluginEmptyState("None", "", "")));
        Assert.Null(RowIcons.ForEmptyState(null));
    }

    [Fact]
    public void TheEmptyViewsIconIsReadFromItsRecord()
    {
        var state = PluginRichUiState.From(_dashboard, [new(LayoutRecordKind.EmptyState, 0, 0, 0, "Nothing here\nTry again", "folder")]);

        Assert.Equal(RowIcons.ByName["folder"], RowIcons.ForEmptyState(state.EmptyState)?.Glyph);
    }

    [Fact]
    public void ARowsChipsKeepTheirOrderTonesAndIcons()
    {
        var chips = RowBadges.ChipsOf(
        [
            new PluginRowBadge("Live", 2, "bolt"),
            new PluginRowBadge("Beta", 0, ""),
        ]);

        Assert.Equal(2, chips.Count);
        Assert.Equal(new BadgeChip("Live", MetricTone.Success, new RowIcon(RowIcons.ByName["bolt"], MetricTone.Success) { HasOwnFill = true }), chips[0]);
        Assert.Equal(new BadgeChip("Beta", MetricTone.Neutral, null), chips[1]);
    }

    [Fact]
    public void AChipsIconTakesItsToneNeutralIncludedAndKeepsItOnASelectedRow()
    {
        var icon = RowBadges.ChipsOf([new PluginRowBadge("Draft", 0, "pencil")])[0].Icon;

        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: false));
        Assert.Equal(RowIconInk.Tone, icon?.Ink(selected: true));
        Assert.Equal(MetricTone.Neutral, icon?.Tone);
    }

    [Fact]
    public void ARowDrawsAtMostFourChips()
    {
        var badges = Enumerable.Range(0, 6).Select(i => new PluginRowBadge($"B{i}", (uint)i, "")).ToArray();

        var chips = RowBadges.ChipsOf(badges);

        Assert.Equal(RowBadges.MaxPerRow, chips.Count);
        Assert.Equal(new[] { "B0", "B1", "B2", "B3" }, chips.Select(c => c.Text));
    }

    [Fact]
    public void TheChipLimitIsTheProtocols()
    {
        var limit = BadgesPerRow().Match(File.ReadAllText(RepoFile("core", "flash-plugin-protocol", "src", "limits.rs")));

        Assert.True(limit.Success, "BADGES_PER_ROW not found");
        Assert.Equal(RowBadges.MaxPerRow, int.Parse(limit.Groups[1].Value, CultureInfo.InvariantCulture));
    }

    [Fact]
    public void ARowWithoutBadgesHasNoChips()
    {
        Assert.Empty(RowBadges.ChipsOf(null));
        Assert.Empty(RowBadges.ChipsOf([]));
    }

    [Fact]
    public void AnUnknownToneDrawsANeutralChip() =>
        Assert.Equal(MetricTone.Neutral, RowBadges.ChipsOf([new PluginRowBadge("New", 99, "")])[0].Tone);

    [Fact]
    public void ARowIsSpokenWithItsChipsInOrder() =>
        Assert.Equal("Build, Live, Beta", RowBadges.SpokenName("Build", RowBadges.ChipsOf([new PluginRowBadge("Live", 2, ""), new PluginRowBadge("Beta", 0, "")])));

    [Fact]
    public void ARowWithoutChipsIsSpokenByItsTitle() => Assert.Equal("Build", RowBadges.SpokenName("Build", RowBadges.ChipsOf(null)));

    [Fact]
    public void ANamedColourOutranksATone()
    {
        Assert.Equal(RowIconInk.Painted, new RowIcon("", MetricTone.Danger) { Rgb = 0x123456 }.Ink(selected: false));
        Assert.Equal(RowIconInk.Tone, new RowIcon("", MetricTone.Danger) { IsPrimary = true }.Ink(selected: false));
    }

    private static PluginMetric Metric(IReadOnlyList<int> sparkline) => new("21°", MetricTone.Accent, null, sparkline);

    private static PluginRichUiState Icon(string name, uint? badgeTone = null, bool backdrop = false)
    {
        var records = new List<LayoutRecord> { new(LayoutRecordKind.RowIcon, 0, 0, 0, "", name) };
        if (badgeTone is { } tone)
        {
            records.Add(new(LayoutRecordKind.Badge, tone, 0, 0, "Live", ""));
        }
        if (backdrop)
        {
            records.Add(new(LayoutRecordKind.Backdrop, 1, 0, 0, "clear-day", ""));
        }
        return PluginRichUiState.From(_dashboard, records);
    }

    // The case labels of the Mac app's coloured symbol switch, its fallback left out.
    private static string[] MacColouredNames()
    {
        var lines = File.ReadAllLines(RepoFile("apps", "mac", "Flash", "Sources", "FlashKit", "Design", "VisualPrimitiveMetrics.swift"));
        var start = Array.FindIndex(lines, l => l.Contains("func styledSymbol", StringComparison.Ordinal));
        Assert.True(start >= 0, "styledSymbol not found");
        var names = new List<string>();
        for (var i = start + 1; i < lines.Length && !lines[i].Contains("default:", StringComparison.Ordinal); i++)
        {
            if (CaseLabels().Match(lines[i]) is { Success: true } labels)
            {
                names.AddRange(Quoted().Matches(labels.Groups[1].Value).Select(m => m.Groups[1].Value));
            }
        }
        return [.. names];
    }

    private static string RepoFile(params string[] parts)
    {
        string[] path = [Path.GetDirectoryName(ThisFile())!, "..", "..", "..", .. parts];
        return Path.GetFullPath(Path.Combine(path));
    }

    private static string ThisFile([CallerFilePath] string self = "") => self;

    [GeneratedRegex(@"pub const BADGES_PER_ROW: usize = (\d+);")]
    private static partial Regex BadgesPerRow();

    [GeneratedRegex(@"^\s*case\s+(.*):\s*$")]
    private static partial Regex CaseLabels();

    [GeneratedRegex(@"""([^""]*)""")]
    private static partial Regex Quoted();
}
