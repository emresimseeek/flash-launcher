using System.Text.Json;
using Flash.Kit.App;
using Flash.Kit.DesktopShell;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Flash.Kit.Support;
using Flash.Kit.SystemMonitor;

namespace Flash.Kit.Tests;

/// <summary>A ticker the test drives by hand.</summary>
internal sealed class ManualTicker : IWidgetTicker
{
    private Action? _tick;

    public bool IsRunning { get; private set; }

    public int Starts { get; private set; }

    public void Start(TimeSpan interval, Action tick)
    {
        _tick = tick;
        IsRunning = true;
        Starts++;
    }

    public void Stop()
    {
        IsRunning = false;
        _tick = null;
    }

    public void Fire(int times = 1)
    {
        for (var i = 0; i < times; i++)
        {
            _tick?.Invoke();
        }
    }
}

/// <summary>The Bento widgets on Windows: wire models, row and page partition, keycap policy, live gating and the settings model.</summary>
public sealed class WidgetsBentoTests
{
    private const string SnapshotJson = """
        {"enabled":true,"compact":false,"show_shortcuts":true,"order":["now_playing","weather","focus_timer"],
         "plugin_slots":["team_status"],"layout":"grid","shortcut_display":"on_modifier","row_count":2,
         "sizes":{"weather":"wide"},"config":{"weather":{"city":"Istanbul","unit":"c"}},
         "cards":[
          {"id":"now_playing","kind":"now_playing","slot":1,"title":"Song","subtitle":"Artist","badge":"Playing","icon":"music",
           "active":true,"action_id":"media_toggle","action_target":"tok","size":"medium","col_span":6,"row_index":0,
           "accent_tone":"rose","status_kind":"live",
           "actions":[{"id":"media_prev","label":"Previous","icon":"backward","target":"tok","style":"icon"}],
           "payload":{"playing":true,"title":"Song","token":"tok"}},
          {"id":"focus_timer","kind":"focus_timer","slot":2,"title":"Focus","subtitle":"","badge":"","icon":"timer",
           "active":false,"action_id":"timer_preset","action_target":"","size":"compact","col_span":6,"row_index":0,
           "accent_tone":"coral","status_kind":"idle","actions":[],"payload":{"default_preset_secs":1500}},
          {"id":"weather","kind":"weather","slot":3,"title":"Istanbul","subtitle":"","badge":"","icon":"cloud.sun",
           "active":false,"action_id":"open_widget_config","action_target":"weather","size":"wide","col_span":12,"row_index":1,
           "accent_tone":"sky","status_kind":"idle","actions":[],"payload":{"configured":true,"city":"Istanbul"}},
          {"id":"plugin:team_status","kind":"plugin","slot":4,"title":"Team Status","subtitle":"","badge":"","icon":"puzzle",
           "active":false,"action_id":"open_plugin","action_target":"team_status","size":"compact","col_span":12,"row_index":0,
           "accent_tone":"slate","status_kind":"idle","actions":[],"payload":{"plugin_id":"team_status","installed":true}}
         ]}
        """;

    [Fact]
    public void EnrichedSnapshotDeserializesEveryField()
    {
        var w = StudioJson.Widgets(SnapshotJson);
        Assert.True(w.IsGrid);
        Assert.Equal("on_modifier", w.ShortcutDisplay);
        Assert.Equal((byte)2, w.RowCount);
        Assert.Equal("wide", w.Sizes["weather"]);
        Assert.Equal("Istanbul", WidgetPayload.Str(w.ConfigOf("weather"), "city"));
        Assert.Equal(["now_playing", "weather", "focus_timer", "plugin:team_status"], w.EnabledIds());

        var media = w.Cards[0];
        Assert.Equal("medium", media.Size);
        Assert.Equal((byte)6, media.ColSpan);
        Assert.Equal("rose", media.AccentTone);
        Assert.Equal("live", media.StatusKind);
        Assert.Equal("media_prev", Assert.Single(media.Actions).Id);
        Assert.True(WidgetPayload.Bool(media.Payload, "playing"));
        Assert.Equal(1500, WidgetPayload.Int(w.Cards[1].Payload, "default_preset_secs"));
        Assert.Equal(0, WidgetPayload.Int(w.Cards[1].Payload, "missing"));
        Assert.Null(WidgetPayload.IntOrNull(w.Cards[1].Payload, "missing"));
        Assert.Equal(BadgeTone.Rose, WidgetValues.ToneOf(media.AccentTone));
        Assert.Equal(BadgeTone.Slate, WidgetValues.ToneOf("unknown"));
    }

    [Fact]
    public void PartitionSplitsRowsByIndexAndSpanAndPagesByLayout()
    {
        var w = StudioJson.Widgets(SnapshotJson);

        var grid = WidgetLayout.Partition(w.Cards, WidgetValues.LayoutGrid);
        Assert.Equal(2, grid.Count);
        Assert.Equal(2, grid[0].Count);
        Assert.Equal(["now_playing", "focus_timer"], grid[0][0].Select(c => c.Id));
        Assert.Equal("weather", Assert.Single(grid[0][1]).Id);
        Assert.Equal("plugin:team_status", Assert.Single(Assert.Single(grid[1])).Id);
        Assert.All(grid.SelectMany(p => p), row => Assert.Equal(WidgetValues.Columns, row.Sum(WidgetLayout.SpanOf)));

        var strip = WidgetLayout.Partition(w.Cards, WidgetValues.LayoutStrip);
        Assert.Equal(3, strip.Count);
        Assert.All(strip, page => Assert.Single(page));
        Assert.Empty(WidgetLayout.Partition([], WidgetValues.LayoutGrid));
    }

    [Fact]
    public void KeycapPolicyFollowsTheShortcutMode()
    {
        Assert.False(WidgetLayout.ShowsOverlayKeycap("on_modifier", altHeld: false));
        Assert.True(WidgetLayout.ShowsOverlayKeycap("on_modifier", altHeld: true));
        Assert.False(WidgetLayout.ShowsOverlayKeycap("always", altHeld: true));
        Assert.True(WidgetLayout.ShowsQuietKeycap("always"));
        Assert.False(WidgetLayout.ShowsQuietKeycap("on_modifier"));
        Assert.False(WidgetLayout.ShowsOverlayKeycap("off", altHeld: true));
        Assert.False(WidgetLayout.ShowsQuietKeycap("off"));
    }

    [Fact]
    public void CommandsCarryTheirFieldsAndConfigKeepsOtherKeys()
    {
        using var layout = JsonDocument.Parse(StudioJson.WidgetsSetLayoutCommand("grid", null));
        Assert.Equal("widgets_set_layout", layout.RootElement.GetProperty("op").GetString());
        Assert.Equal("grid", layout.RootElement.GetProperty("layout").GetString());
        Assert.False(layout.RootElement.TryGetProperty("shortcut_display", out _));

        using var size = JsonDocument.Parse(StudioJson.WidgetsSetSizeCommand("weather", null));
        Assert.Equal(JsonValueKind.Null, size.RootElement.GetProperty("size").ValueKind);

        var w = StudioJson.Widgets(SnapshotJson);
        using var config = JsonDocument.Parse(StudioJson.WidgetsSetConfigCommand("weather", w.ConfigOf("weather"), "unit", "f"));
        var cfg = config.RootElement.GetProperty("config");
        Assert.Equal("Istanbul", cfg.GetProperty("city").GetString());
        Assert.Equal("f", cfg.GetProperty("unit").GetString());

        using var flag = JsonDocument.Parse(StudioJson.WidgetsSetConfigCommand("world_clock", default, "hour_12", true));
        Assert.True(flag.RootElement.GetProperty("config").GetProperty("hour_12").GetBoolean());

        using var task = JsonDocument.Parse(StudioJson.WidgetsToggleTaskCommand("t1"));
        Assert.Equal("t1", task.RootElement.GetProperty("task_id").GetString());
    }

    [Fact]
    public void FingerprintChangesWithLayoutSizeAndPayload()
    {
        var w = StudioJson.Widgets(SnapshotJson);
        var same = StudioJson.Widgets(SnapshotJson);
        Assert.Equal(WidgetValues.Fingerprint(w), WidgetValues.Fingerprint(same));
        Assert.NotEqual(WidgetValues.Fingerprint(w), WidgetValues.Fingerprint(w with { Layout = "strip" }));
        Assert.NotEqual(WidgetValues.Fingerprint(w), WidgetValues.Fingerprint(w with { Sizes = new Dictionary<string, string>() }));
        var changedCard = w.Cards[0] with { Badge = "Paused" };
        Assert.NotEqual(WidgetValues.CardKey(w.Cards[0]), WidgetValues.CardKey(changedCard));
    }

    [Fact]
    public void LiveCoordinatorRunsNothingUnlessVisibleAndEnabled()
    {
        var ticker = new ManualTicker();
        var watches = new List<bool>();
        var weatherReads = new List<string>();
        var samples = 0;
        var refreshes = 0;
        var live = new WidgetLiveCoordinator(ticker, new WidgetLiveSources
        {
            SampleSystem = () =>
            {
                samples++;
                return new TrayMonitorSnapshot(40, 55, 1, 2);
            },
            SampleExtras = () => new WidgetSystemExtras(70, 80, Charging: true),
            WatchMedia = watches.Add,
            ReadMedia = () => new WidgetLiveMedia("tok", "Song", "Artist", "Player", IsPlaying: true, 0.5),
            ReadTimer = () => new ShellTimer(true, true, 60_000, ShellTimerMode.Focus, 1_500_000),
            FetchWeather = weatherReads.Add,
            RefreshSnapshot = () => refreshes++,
        });
        var disabled = StudioJson.Widgets(SnapshotJson) with { Enabled = false };
        var enabled = StudioJson.Widgets(SnapshotJson);

        live.SetActive(visible: true, disabled);
        Assert.False(live.IsActive);
        Assert.False(live.HasRunningWork);

        live.SetActive(visible: false, enabled);
        Assert.False(live.HasRunningWork);

        live.SetActive(visible: true, enabled);
        Assert.True(live.IsActive);
        Assert.True(ticker.IsRunning);
        Assert.Equal([true], watches);
        Assert.Equal(["Istanbul"], weatherReads);
        Assert.Equal("Song", live.Media?.Title);
        Assert.True(live.Timer.IsRunning);
        Assert.Equal(0, samples);

        // Showing again within the freshness window neither restarts the ticker nor re-reads the weather.
        live.SetActive(visible: true, enabled);
        Assert.Equal(1, ticker.Starts);
        Assert.Single(weatherReads);

        ticker.Fire(WidgetLiveCoordinator.RefreshTicks);
        Assert.Equal(1, refreshes);

        live.SetActive(visible: false, enabled);
        Assert.False(live.IsActive);
        Assert.False(ticker.IsRunning);
        Assert.False(live.HasRunningWork);
        Assert.Equal([true, false], watches);
        Assert.Null(live.Media);
    }

    [Fact]
    public void LiveCoordinatorSamplesSystemOnlyWithItsCard()
    {
        var ticker = new ManualTicker();
        var samples = 0;
        var resets = 0;
        var live = new WidgetLiveCoordinator(ticker, new WidgetLiveSources
        {
            SampleSystem = () =>
            {
                samples++;
                return new TrayMonitorSnapshot(150, 50, 1, 2);
            },
            SampleExtras = () => new WidgetSystemExtras(30, null, Charging: false),
            ResetSystem = () => resets++,
        });
        var snap = new WidgetsSnapshot
        {
            Enabled = true,
            Cards = [new WidgetCard { Id = "system_monitor", Kind = "system_monitor", ColSpan = 12 }],
        };
        live.SetActive(visible: true, snap);
        Assert.Equal(1, samples);
        Assert.Equal(100, live.System?.CpuPercent);
        Assert.Null(live.System?.BatteryPercent);
        ticker.Fire(WidgetLiveCoordinator.SystemTicks * 3);
        Assert.Equal(4, samples);
        Assert.True(live.System!.CpuHistory.Count <= WidgetLiveCoordinator.HistoryLength);
        live.Deactivate();
        Assert.Null(live.System);
        Assert.Equal(1, resets);
    }

    [Fact]
    public void SettingsModelDrivesLayoutSizeConfigAndGalleryThroughTheCore()
    {
        using var scratch = new Scratch("studio-widgets-bento");
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        using var core = start.Core!;
        var client = new CoreClient(core);
        var controller = new StudioController(new CoreStudio(client), new FakeStudioHost(), _ => { });
        using var page = new WidgetsPageModel(client, new SettingsServices { Studio = controller, CopyText = _ => { } });
        page.Reload();

        Assert.True(page.SetWidgetsEnabled(true));
        Assert.True(page.SetLayout(WidgetValues.LayoutGrid));
        Assert.True(page.Widgets.IsGrid);
        Assert.False(page.Widgets.Compact);
        Assert.False(page.SetLayout("diagonal"));

        Assert.True(page.SetShortcutDisplay(WidgetValues.ShortcutsAlways));
        Assert.Equal("always", page.Widgets.ShortcutDisplay);
        Assert.True(page.SetShortcutDisplay(WidgetValues.ShortcutsOff));
        Assert.False(page.Widgets.ShowShortcuts);

        Assert.True(page.SetSize("now_playing", WidgetValues.SizeWide));
        Assert.Equal("wide", page.Widgets.SizeOf("now_playing"));
        Assert.Equal((byte)12, page.Widgets.Cards.First(c => c.Id == "now_playing").ColSpan);

        Assert.True(page.AddWidget("weather"));
        Assert.True(page.IsActive("weather"));
        Assert.True(page.SetConfig("weather", "city", "Istanbul"));
        Assert.True(page.SetConfig("weather", "unit", "f"));
        Assert.Equal("Istanbul", WidgetPayload.Str(page.Widgets.ConfigOf("weather"), "city"));
        Assert.Equal("f", WidgetPayload.Str(page.Widgets.ConfigOf("weather"), "unit"));

        Assert.True(page.AddWidget("plugin:sample_plugin"));
        Assert.Contains("plugin:sample_plugin", page.ActiveIds);
        Assert.False(page.CanMove("plugin:sample_plugin", -1));
        Assert.True(page.RemoveWidget("plugin:sample_plugin"));
        Assert.DoesNotContain("plugin:sample_plugin", page.ActiveIds);

        Assert.True(page.RemoveWidget("weather"));
        Assert.False(page.IsActive("weather"));
        Assert.All(WidgetLayout.Partition(page.Widgets.Cards, WidgetValues.LayoutGrid).SelectMany(p => p),
            row => Assert.Equal(WidgetValues.Columns, row.Sum(WidgetLayout.SpanOf)));
    }

    [Fact]
    public void SettingsPreviewActivatesLiveCoordinatorAndDeactivatesOnDispose()
    {
        using var scratch = new Scratch("studio-widgets-preview-live");
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        using var core = start.Core!;
        var client = new CoreClient(core);
        var controller = new StudioController(new CoreStudio(client), new FakeStudioHost(), _ => { });
        var ticker = new ManualTicker();
        var samples = 0;
        var live = new WidgetLiveCoordinator(ticker, new WidgetLiveSources
        {
            SampleSystem = () =>
            {
                samples++;
                return new TrayMonitorSnapshot(42, 64, 1, 2);
            },
            SampleExtras = () => new WidgetSystemExtras(51, 88, Charging: true),
        });
        var page = new WidgetsPageModel(client, new SettingsServices
        {
            Studio = controller,
            CopyText = _ => { },
            WidgetLive = live,
            SetWidgetPreviewLive = (visible, snap) => live.SetActive(visible, snap),
        });
        page.Reload();
        Assert.Same(live, page.WidgetLive);
        Assert.False(live.IsActive);

        Assert.True(page.SetWidgetsEnabled(true));
        if (!page.IsActive("system_monitor"))
        {
            Assert.True(page.AddWidget("system_monitor"));
        }

        page.SetPreviewLive(true);
        Assert.True(live.IsActive);
        Assert.Equal(42, live.System?.CpuPercent);
        Assert.Equal(64, live.System?.RamPercent);
        Assert.True(samples >= 1);

        page.Dispose();
        Assert.False(live.IsActive);
        Assert.False(live.HasRunningWork);
    }
}
