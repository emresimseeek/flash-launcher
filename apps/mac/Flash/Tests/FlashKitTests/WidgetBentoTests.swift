import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class StubSystemSampler: SystemSampler, @unchecked Sendable {
    private let lock = NSLock()
    private var calls = 0

    var sampleCallCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return calls
    }

    func sample(includeSlow: Bool) -> MonitorSample {
        lock.lock()
        calls += 1
        let n = calls
        lock.unlock()
        let busy = UInt64(n) * 30
        let total = UInt64(n) * 100
        return MonitorSample(
            flags: [.hasDisk, .hasBattery, .charging],
            takenAtNs: UInt64(n) * 1_000_000_000,
            cpuBusyTicks: busy,
            cpuTotalTicks: total,
            memoryTotalBytes: 16_000_000_000,
            memoryUsedBytes: 8_000_000_000,
            diskTotalBytes: 500_000_000_000,
            diskAvailableBytes: 250_000_000_000,
            netReceivedBytes: UInt64(n) * 10_000,
            netSentBytes: UInt64(n) * 4_000,
            cpuCount: 8,
            batteryPercent: 84,
            batteryMinutes: 45,
            diskName: "Macintosh HD"
        )
    }
}

@MainActor
private final class BentoCoreFixture {
    let scratch: Scratch
    let core: Core

    init(_ name: String) throws {
        scratch = Scratch(name)
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.snippetTemplates, .notes],
            randomKey: [UInt8](repeating: 0x3C, count: 32),
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { _ in }
    }
}

@MainActor
@Suite(.serialized) struct WidgetBentoTests {
    @Test("WidgetsSnapshotDTO decodes all PR #71 enriched Bento fields and actions payload")
    func enrichedSnapshotDecoding() throws {
        let json = """
            {
              "enabled": true,
              "compact": false,
              "show_shortcuts": true,
              "order": ["now_playing", "next_event", "weather"],
              "plugin_slots": ["github"],
              "layout": "grid",
              "shortcut_display": "on_modifier",
              "row_count": 2,
              "sizes": {"now_playing": "wide", "weather": "compact"},
              "config": {"weather": {"city": "Istanbul", "unit": "c"}},
              "cards": [
                {
                  "id": "next_event",
                  "kind": "next_event",
                  "slot": 1,
                  "title": "Design Sync",
                  "subtitle": "Work · Join",
                  "badge": "In 12m",
                  "icon": "calendar",
                  "active": true,
                  "action_id": "join_meeting",
                  "action_target": "https://meet.google.com/abc",
                  "secondary_action_id": null,
                  "size": "medium",
                  "col_span": 6,
                  "row_index": 0,
                  "accent_tone": "indigo",
                  "status_kind": "urgent",
                  "actions": [
                    {"id": "join_meeting", "label": "Join", "icon": "video", "target": "https://meet.google.com/abc", "style": "primary"}
                  ],
                  "payload": {
                    "upcoming_count": 3,
                    "video_provider": "Meet",
                    "join_url": "https://meet.google.com/abc"
                  }
                }
              ]
            }
            """
        let snap = try #require(StudioJSON.decode(WidgetsSnapshotDTO.self, json))
        #expect(snap.enabled == true)
        #expect(snap.layout == "grid")
        #expect(snap.shortcutDisplay == "on_modifier")
        #expect(snap.rowCount == 2)
        #expect(snap.sizes["now_playing"] == "wide")
        #expect(snap.config["weather"]?["city"]?.stringValue == "Istanbul")
        #expect(snap.pluginSlots == ["github"])

        let card = try #require(snap.cards.first)
        #expect(card.size == "medium")
        #expect(card.colSpan == 6)
        #expect(card.rowIndex == 0)
        #expect(card.accentTone == "indigo")
        #expect(card.statusKind == "urgent")
        #expect(card.actions.count == 1)
        #expect(card.actions[0].id == "join_meeting")
        #expect(card.actions[0].style == "primary")
        #expect(card.payload["upcoming_count"]?.intValue == 3)
        #expect(card.payload["video_provider"]?.stringValue == "Meet")
    }

    @Test("Shortcut display policy hides keycaps at rest in on_modifier mode and reveals on Option+Cmd")
    func shortcutDisplayModifierGating() {
        #expect(WidgetShortcutBadgePolicy.shouldShowKeycap(displayMode: "on_modifier", modifierHeld: false) == false)
        #expect(WidgetShortcutBadgePolicy.shouldShowKeycap(displayMode: "on_modifier", modifierHeld: true) == true)
        #expect(WidgetShortcutBadgePolicy.isModifierOverlay(displayMode: "on_modifier", modifierHeld: true) == true)

        #expect(WidgetShortcutBadgePolicy.shouldShowKeycap(displayMode: "always", modifierHeld: false) == true)
        #expect(WidgetShortcutBadgePolicy.isModifierOverlay(displayMode: "always", modifierHeld: true) == false)

        #expect(WidgetShortcutBadgePolicy.shouldShowKeycap(displayMode: "off", modifierHeld: false) == false)
        #expect(WidgetShortcutBadgePolicy.shouldShowKeycap(displayMode: "off", modifierHeld: true) == false)
    }

    @Test("Bento layout partitioner packs 12-col rows flush with zero right-edge voids and paginates overflow")
    func bentoPartitionerAndFlushWidths() {
        func makeCard(_ id: String, span: UInt8, row: UInt8) -> WidgetCardDTO {
            WidgetCardDTO(
                id: id, kind: id, slot: 1, title: id, subtitle: "", badge: "", icon: "calendar",
                active: false, actionId: "", actionTarget: "", colSpan: span, rowIndex: row)
        }
        let cards = [
            makeCard("a", span: 6, row: 0),
            makeCard("b", span: 6, row: 0),
            makeCard("c", span: 4, row: 0),
            makeCard("d", span: 4, row: 0),
            makeCard("e", span: 4, row: 0),
        ]
        let stripPages = WidgetBentoLayoutPartitioner.partition(cards: cards, layoutMode: "strip")
        #expect(stripPages.count == 2)
        #expect(stripPages[0].count == 1)
        #expect(stripPages[0][0].count == 2)
        #expect(stripPages[1][0].count == 3)

        let widths = WidgetBentoLayoutPartitioner.cardWidths(
            for: stripPages[1][0], availableWidth: 718, gap: 10)
        let total = widths.reduce(0, +) + 20
        #expect(total == 718)
    }

    @Test("WidgetLiveCoordinator keeps 0 timers and 0 samples when disabled or hidden, activates cleanly when visible")
    func liveCoordinatorZeroIdleLifecycle() {
        let sampler = StubSystemSampler()
        let coordinator = WidgetLiveCoordinator(sampler: sampler)

        // Disabled snapshot: 0 timers, 0 samples.
        let disabledSnap = WidgetsSnapshotDTO(enabled: false)
        coordinator.setActive(true, snapshot: disabledSnap)
        #expect(coordinator.isActive == false)
        #expect(coordinator.hasActiveTimers == false)
        #expect(sampler.sampleCallCount == 0)

        // Enabled snapshot while hidden: 0 timers, 0 samples.
        let enabledSnap = WidgetsSnapshotDTO(
            enabled: true,
            order: ["now_playing", "system_monitor", "world_clock", "focus_timer"],
            cards: [
                WidgetCardDTO(
                    id: "now_playing", kind: "now_playing", slot: 1, title: "Nothing Playing", subtitle: "",
                    badge: "Idle", icon: "music", active: false, actionId: "media_toggle", actionTarget: ""),
                WidgetCardDTO(
                    id: "system_monitor", kind: "system_monitor", slot: 2, title: "System", subtitle: "",
                    badge: "Live", icon: "cpu", active: false, actionId: "open_monitor", actionTarget: ""),
                WidgetCardDTO(
                    id: "world_clock", kind: "world_clock", slot: 3, title: "World Clock", subtitle: "",
                    badge: "Global", icon: "globe", active: false, actionId: "open_world_clock", actionTarget: ""),
                WidgetCardDTO(
                    id: "focus_timer", kind: "focus_timer", slot: 4, title: "Timer", subtitle: "",
                    badge: "25:00", icon: "timer", active: false, actionId: "timer_preset", actionTarget: "1500"),
            ]
        )
        coordinator.setActive(false, snapshot: enabledSnap)
        #expect(coordinator.isActive == false)
        #expect(coordinator.hasActiveTimers == false)
        #expect(sampler.sampleCallCount == 0)

        // Visible + enabled: activates live feeds and populates World Clock immediately.
        coordinator.setActive(true, snapshot: enabledSnap)
        #expect(coordinator.isActive == true)
        #expect(coordinator.hasActiveTimers == true)
        #expect(coordinator.worldClock != nil)
        #expect(coordinator.worldClock?.cities.count == 4)

        // Media push hydrates live title & playing state.
        let track = NowPlayingTrackItem(
            token: "spotify", title: "Time", artist: "Hans Zimmer", album: "Inception",
            appName: "Spotify", bundleID: "com.spotify.client", isPlaying: true,
            canFavorite: false, isFavorited: false, durationSeconds: 275, positionSeconds: 42)
        coordinator.syncMedia(track: track)
        #expect(coordinator.media.isAvailable == true)
        #expect(coordinator.media.title == "Time")
        #expect(coordinator.media.isPlaying == true)

        // Hide immediately stops all timers.
        coordinator.setActive(false, snapshot: enabledSnap)
        #expect(coordinator.isActive == false)
        #expect(coordinator.hasActiveTimers == false)
        coordinator.shutdown()
    }

    @Test("WeatherWidgetService parses Open-Meteo responses and respects 15-minute in-memory cache")
    func weatherServiceCacheAndParsing() async throws {
        let counter = WeatherCallCounter()
        let geoJSON = """
            {"results":[{"name":"Istanbul","country":"Turkey","latitude":41.008,"longitude":28.978}]}
            """
        let forecastJSON = """
            {
              "current":{"time":"2026-12-15T14:00","temperature_2m":18.4,"weather_code":2,"is_day":1},
              "daily":{"temperature_2m_max":[21.0],"temperature_2m_min":[12.2]},
              "hourly":{
                "time":["2026-12-15T14:00","2026-12-15T15:00","2026-12-15T16:00","2026-12-15T17:00","2026-12-15T18:00"],
                "temperature_2m":[18.0,17.0,16.0,15.0,14.0],
                "weather_code":[2,2,3,61,0],
                "is_day":[1,1,1,0,0]
              }
            }
            """
        let service = WeatherWidgetService(loader: { url in
            counter.increment()
            let response = HTTPURLResponse(
                url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
            let payload = url.absoluteString.contains("geocoding") ? geoJSON : forecastJSON
            return (Data(payload.utf8), response)
        })

        let first = try #require(await service.fetchWeather(city: "Istanbul"))
        #expect(first.city == "Istanbul")
        #expect(first.tempC == 18)
        #expect(first.highC == 21)
        #expect(first.lowC == 12)
        #expect(first.condition == "Partly Cloudy")
        #expect(!first.hourly.isEmpty)
        #expect(counter.count == 2)  // 1 geocode + 1 forecast

        // Second fetch within 15 minutes hits memory cache with zero network requests.
        let second = try #require(await service.fetchWeather(city: "Istanbul"))
        #expect(second == first)
        #expect(counter.count == 2)
    }

    @Test("ThemeStudioModel persists widgets layout, shortcut_display, size, config, reorder, and plugin slots")
    func widgetsSettingsModelCommands() throws {
        let fx = try BentoCoreFixture("m7-widgets-studio")
        let model = ThemeStudioModel(core: fx.core)
        defer { model.detach() }

        #expect(model.widgetsEnabled == false)
        model.setWidgetsEnabled(true)
        #expect(model.widgetsEnabled == true)
        #expect(model.widgetCards.count == 4)

        // Layout mode: strip -> grid.
        model.setWidgetsLayout("grid")
        #expect(model.widgetsLayout == "grid")
        #expect(model.widgetsCompact == false)

        // Shortcut display: on_modifier -> always -> off.
        model.setWidgetsShortcutDisplay("always")
        #expect(model.widgetsShortcutDisplay == "always")
        #expect(model.widgetsShowShortcuts == true)
        model.setWidgetsShortcutDisplay("off")
        #expect(model.widgetsShortcutDisplay == "off")
        #expect(model.widgetsShowShortcuts == false)

        // Toggle Weather widget on and set its size override to wide.
        model.toggleWidget("weather", enabled: true)
        #expect(model.isWidgetEnabled("weather") == true)
        model.setWidgetSize(id: "weather", size: "wide")
        #expect(model.resolvedWidgetSize(for: "weather") == "wide")
        #expect(model.widgetCards.first(where: { $0.id == "weather" })?.size == "wide")

        // Per-widget config: weather city & unit.
        model.setWidgetConfig(id: "weather", config: ["city": "Istanbul", "unit": "f"])
        let cfg = model.widgetConfigObject(for: "weather")
        #expect(cfg["city"]?.stringValue == "Istanbul")
        #expect(cfg["unit"]?.stringValue == "f")

        // Drag-reorder widget slots.
        let originalFirst = try #require(model.widgetOrder.first)
        let originalSecond = model.widgetOrder[1]
        model.reorderWidget(sourceId: originalSecond, toTargetId: originalFirst)
        #expect(model.widgetOrder.first == originalSecond)

        // Plugin slot toggle.
        model.togglePluginWidget("demo-plugin", enabled: true)
        #expect(model.isPluginWidgetEnabled("demo-plugin") == true)
        #expect(model.widgetCards.contains(where: { $0.id == "plugin:demo-plugin" }))
    }
}

private final class WeatherCallCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var value = 0
    var count: Int {
        lock.lock()
        defer { lock.unlock() }
        return value
    }
    func increment() {
        lock.lock()
        value += 1
        lock.unlock()
    }
}
