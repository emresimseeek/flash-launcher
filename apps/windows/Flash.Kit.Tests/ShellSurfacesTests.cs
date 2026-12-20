using System.Text.Json;
using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The helper's island and top bar as Flash.exe drives them: their settings in <c>config</c>, the
/// <c>activity</c> lines, the bar's reach in <c>state</c>, and the new switches in the saved file.</summary>
public sealed class ShellSurfacesTests
{
    [Fact]
    public void ConfigCarriesTheIslandAndTheBarWithEveryChip()
    {
        var shell = DesktopShellSettings.Default with
        {
            IslandEnabled = true,
            TopBarEnabled = true,
            TopBarReserveSpace = true,
            ShowWeatherChip = true,
            ShowNetworkChip = false,
        };

        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(shell, dark: true, icons: null));
        var root = doc.RootElement;

        Assert.True(root.GetProperty("theme").GetProperty("dark").GetBoolean());
        var dock = root.GetProperty("dock");
        Assert.True(dock.ValueKind == JsonValueKind.Object);
        Assert.False(dock.GetProperty("file_explorer_button").GetBoolean());
        var island = root.GetProperty("island");
        Assert.True(island.GetProperty("enabled").GetBoolean());
        Assert.False(island.GetProperty("hide_idle").GetBoolean());
        Assert.True(island.GetProperty("hover_expand").GetBoolean());
        Assert.True(island.GetProperty("ambient").GetBoolean());
        var bar = root.GetProperty("top_bar");
        Assert.True(bar.GetProperty("enabled").GetBoolean());
        Assert.True(bar.GetProperty("reserve").GetBoolean());
        var chips = bar.GetProperty("chips");
        string[] keys = ["clock", "calendar", "audio", "brightness", "battery", "network", "telemetry", "weather", "notifications", "privacy", "keep_awake", "wireless_battery", "tray", "timer"];
        Assert.Equal(keys, chips.EnumerateObject().Select(p => p.Name).ToArray());
        Assert.True(chips.GetProperty("weather").GetBoolean());
        Assert.False(chips.GetProperty("network").GetBoolean());
    }

    // Byte for byte the payload the helper's own Rust tests read (island/activity_tests.rs).
    [Fact]
    public void TheActivityLineIsTheOneTheHelperReads()
    {
        var media = new ShellMedia(true, true, "Song", "Band", "Player", "tok", "key");
        var timer = new ShellTimer(true, true, 61_000, ShellTimerMode.Focus);
        var next = new ShellCalendarEvent("Standup", 1_000, 2_000);

        var json = ShellActivityJson.Full(ShellDictationPhase.Listening, 0.25, timer, media, @"C:\a.img", next);

        Assert.Equal(
            """{"dictation":{"phase":"listening","level":0.25},"timer":{"running":true,"shown_ms":61000,"mode":"focus"},"media":{"title":"Song","artist":"Band","app":"Player","playing":true,"art":"C:\\a.img"},"calendar":{"title":"Standup","starts_ms":1000,"ends_ms":2000},"weather":null}""",
            json);
        Assert.Equal("""{"t":"activity","v":1,"activity":{"x":1}}""", ShellHelperProtocol.Activity("""{"x":1}"""));
    }

    [Fact]
    public void ACountdownSendsItsLengthForTheRing()
    {
        var timer = new ShellTimer(true, true, 61_000, ShellTimerMode.Focus, TotalMs: 1_500_000);
        var json = ShellActivityJson.Full(ShellDictationPhase.Idle, 0, timer, ShellMedia.None, null, null);
        Assert.Contains("\"timer\":{\"running\":true,\"shown_ms\":61000,\"total_ms\":1500000,\"mode\":\"focus\"}", json, StringComparison.Ordinal);
    }

    [Fact]
    public void EndedPartsAreWrittenAsNullSoTheHelperClearsThem()
    {
        var json = ShellActivityJson.Full(ShellDictationPhase.Idle, 0, ShellTimer.None, ShellMedia.None, null, null);

        Assert.Equal("""{"dictation":null,"timer":null,"media":null,"calendar":null,"weather":null}""", json);
    }

    [Fact]
    public void ALevelUpdateCarriesDictationAlone()
    {
        Assert.Equal("""{"dictation":{"phase":"transcribing","level":1}}""", ShellActivityJson.Level(ShellDictationPhase.Transcribing, 7));
        Assert.Equal("""{"dictation":{"phase":"listening","level":0}}""", ShellActivityJson.Level(ShellDictationPhase.Listening, double.NaN));
    }

    [Fact]
    public void StateReportsHowFarTheTopSurfacesReach()
    {
        var m = ShellHelperProtocol.Parse("""{"appbar_px":0,"surfaces":["island","top_bar"],"t":"state","taskbar_hidden":false,"top_px":60,"v":1}""");

        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.State) { TopPx = 60 }, m);
    }

    [Fact]
    public void TheNewSwitchesRoundTripAndOldFilesKeepTheirDefaults()
    {
        var changed = DesktopShellSettings.Default with
        {
            IslandHoverExpand = false,
            IslandAmbient = false,
            TopBarAppName = false,
            ShowCalendarChip = false,
            ShowBrightnessChip = true,
            ShowBatteryChip = false,
            ShowNetworkChip = false,
            ShowWeatherChip = true,
            ShowNotificationsChip = true,
            ShowPrivacyDots = true,
            ShowKeepAwakeChip = true,
            ShowWirelessBatteryChip = true,
        };

        Assert.Equal(changed, FileDesktopShellStore.Parse(FileDesktopShellStore.Serialize(changed)));
        var old = FileDesktopShellStore.Parse("""{"island":true,"top_bar":true,"chip_stats":true}"""u8);
        Assert.True(old.IslandHoverExpand && old.IslandAmbient && old.TopBarAppName && old.ShowBatteryChip);
        Assert.False(old.ShowCalendarChip || old.ShowNetworkChip || old.ShowBrightnessChip || old.ShowWeatherChip || old.ShowNotificationsChip);
        Assert.False(old.ShowPrivacyDots || old.ShowKeepAwakeChip || old.ShowWirelessBatteryChip);
    }

    [Fact]
    public void ANewBarIsCalmWithOnlyAudioBatteryAndTheClock()
    {
        var d = DesktopShellSettings.Default;
        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(d, dark: true, icons: null));
        var on = doc.RootElement.GetProperty("top_bar").GetProperty("chips").EnumerateObject()
            .Where(p => p.Value.GetBoolean())
            .Select(p => p.Name)
            .ToArray();

        Assert.Equal(["clock", "audio", "battery", "tray"], on);
        Assert.False(d.ShowTimerChip || d.ShowCalendarChip || d.ShowNetworkChip);
    }

    [Fact]
    public void TheWaveFourChipsReachTheHelperUnderTheirOwnKeys()
    {
        var shell = DesktopShellSettings.Default with { ShowPrivacyDots = true, ShowKeepAwakeChip = false, ShowWirelessBatteryChip = true };
        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(shell, dark: false, icons: null));
        var chips = doc.RootElement.GetProperty("top_bar").GetProperty("chips");

        Assert.True(chips.GetProperty("privacy").GetBoolean());
        Assert.False(chips.GetProperty("keep_awake").GetBoolean());
        Assert.True(chips.GetProperty("wireless_battery").GetBoolean());
    }

    [Fact]
    public void TheAccentReachesTheHelperAsHexAndIsLeftOutWhenUnset()
    {
        var shell = DesktopShellSettings.Default;
        using var withAccent = JsonDocument.Parse(ShellHelperProtocol.Settings(shell, dark: true, icons: null, accent: 0x4C8DFF));
        Assert.Equal("#4C8DFF", withAccent.RootElement.GetProperty("theme").GetProperty("accent").GetString());
        Assert.True(withAccent.RootElement.GetProperty("theme").GetProperty("dark").GetBoolean());
        using var without = JsonDocument.Parse(ShellHelperProtocol.Settings(shell, dark: true, icons: null));
        Assert.False(without.RootElement.GetProperty("theme").TryGetProperty("accent", out _));
    }

    [Fact]
    public void EveryNewSwitchHasASetterThatSaves()
    {
        var store = new InMemoryDesktopShellStore();
        var session = new DesktopShellSession(store);

        session.SetIslandHoverExpand(false);
        session.SetIslandAmbient(false);
        session.SetTopBarAppName(false);
        session.SetCalendarChip(false);
        session.SetBrightnessChip(true);
        session.SetBatteryChip(false);
        session.SetNetworkChip(false);
        session.SetWeatherChip(true);
        session.SetNotificationsChip(true);
        session.SetCalendarChip(true);
        session.SetNetworkChip(true);
        session.SetPrivacyDots(true);
        session.SetKeepAwakeChip(true);
        session.SetWirelessBatteryChip(true);

        Assert.Equal(12, store.Saves);
        var s = store.Settings;
        Assert.False(s.IslandHoverExpand || s.IslandAmbient || s.TopBarAppName || s.ShowBatteryChip);
        Assert.True(s.ShowBrightnessChip && s.ShowWeatherChip && s.ShowNotificationsChip && s.ShowCalendarChip && s.ShowNetworkChip);
        Assert.True(s.ShowPrivacyDots && s.ShowKeepAwakeChip && s.ShowWirelessBatteryChip);
    }

    [Fact]
    public void DockFileExplorerButtonReachesTheHelper()
    {
        var shell = DesktopShellSettings.Default with
        {
            Dock = DockSettings.Default with { ShowStartButton = true, ShowFileExplorerButton = true },
        };

        using var doc = JsonDocument.Parse(ShellHelperProtocol.Settings(shell, dark: true, icons: null));
        var dock = doc.RootElement.GetProperty("dock");

        Assert.True(dock.GetProperty("start_button").GetBoolean());
        Assert.True(dock.GetProperty("file_explorer_button").GetBoolean());
    }
}
