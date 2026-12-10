import FlashCore
import Foundation
import Testing

@Suite("Plugin Pages Bridge")
struct PluginPagesTests {
    @Test func gridAgendaDetailFormAndHelpRoundTripThroughSwiftWrapper() throws {
        let root = testDataDirectory("flash-pages")
        let pluginDir = root.appending(path: "views-plugin")
        try FileManager.default.createDirectory(at: pluginDir, withIntermediateDirectories: true)
        try """
        {
          "id": "me/views",
          "name": "Views",
          "version": "1.0.0",
          "description": "Test views plugin",
          "author": "Test",
          "api": "1.0",
          "keyword": "vw",
          "runtime": "node",
          "main": "main.mjs"
        }
        """.write(to: pluginDir.appending(path: "plugin.json"), atomically: true, encoding: .utf8)
        try """
        export default {
          query(_text, ctx) {
            return new Promise((_resolve, reject) => {
              ctx.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
            });
          },
        };
        """
        .write(to: pluginDir.appending(path: "main.mjs"), atomically: true, encoding: .utf8)
        try "# Setup\n\nEnter your **token**.\n"
            .write(to: pluginDir.appending(path: "help.md"), atomically: true, encoding: .utf8)

        let dataDir = root.appending(path: "data")
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        let core = try Core(
            dataDirectory: dataDir,
            features: [.pluginViews]
        ) { _ in }
        try core.installPlugin(folder: pluginDir)

        // help.md compiles to document runs.
        let help = try core.pluginHelp(plugin: "me/views")
        #expect(help.contains { $0.block == .heading && $0.text == "Setup" })
        #expect(help.contains { $0.style.contains(.strong) && $0.text == "token" })

        // Feed a push action reply for a form page, inspect it, submit invalid values, read errors.
        let formPush = """
            {"then":{"kind":"push","view":{"kind":"form","id":"f1","title":"New Item","fields":[{"kind":"text","id":"title","title":"Title","required":true}]}}}
            """
        try core.testPluginFeed(plugin: "me/views", kind: "action", json: formPush)

        let (info, payload) = try core.pageGet(plugin: "me/views", pageNo: 1)
        #expect(info.kind == .form)
        #expect(info.depth == 1)
        if case .form(let records) = payload {
            #expect(records.contains { $0.kind == .field && $0.id == "title" })
        } else {
            Issue.record("expected form payload")
        }

        try core.formSubmit(plugin: "me/views", pageNo: 1, values: ["title": ""])
        let state = try core.pageState(plugin: "me/views", pageNo: 1)
        let hasRequiredError = state.contains { rec in
            rec.kind == .error && rec.fieldNo == 0 && rec.text == "Required"
        }
        #expect(hasRequiredError)

        let top = try core.pageClose(plugin: "me/views", pageNo: 1)
        #expect(top == 0)
    }

    @Test func api113DashboardHeroMetricsSparklineAndGridCellStylesRoundTrip() async throws {
        let root = testDataDirectory("flash-pages-v113")
        let pluginDir = root.appending(path: "dash-plugin")
        try FileManager.default.createDirectory(at: pluginDir, withIntermediateDirectories: true)
        try """
        {
          "id": "me/dash",
          "name": "Dash",
          "version": "1.0.0",
          "description": "API 1.13 test plugin",
          "author": "Test",
          "api": "1.0",
          "keyword": "ds",
          "runtime": "node",
          "main": "main.mjs"
        }
        """.write(to: pluginDir.appending(path: "plugin.json"), atomically: true, encoding: .utf8)
        try """
        export default {
          query(_text, ctx) {
            return new Promise((_resolve, reject) => {
              ctx.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
            });
          },
        };
        """
        .write(to: pluginDir.appending(path: "main.mjs"), atomically: true, encoding: .utf8)

        let dataDir = root.appending(path: "data")
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        let log = EventLog()
        let core = try Core(
            dataDirectory: dataDir,
            features: [.pluginViews, .pluginRichUI]
        ) { event in
            MainActor.assumeIsolated { log.record(event) }
        }
        try core.installPlugin(folder: pluginDir)

        // 1. Dashboard + Hero + Metric + Sparkline round-trip.
        let dashQuery = """
            {"layout":{"kind":"dashboard","columns":3},"hero":"dl","rows":[
              {"id":"dl","title":"Download","metric":{"value":"412.6 Mbps","progress":0.825,"tone":"accent","series":[10,20,30]}},
              {"id":"ul","title":"Upload","metric":{"value":"94.2 Mbps","tone":"success"}}
            ]}
            """
        try core.testPluginFeed(plugin: "me/dash", kind: "query", json: dashQuery)
        let q1 = try core.search("", scope: .plugin, limit: 10, plugin: "me/dash")
        let b1 = try await log.block(q1)
        let (dashInfo, dashRecs) = try core.blockLayout(queryNo: q1, blockNo: b1.blockNo)
        #expect(dashInfo.kind == .dashboard)
        #expect(dashInfo.columns == 3)
        #expect(dashRecs.contains { $0.kind == .hero && $0.row == 0 })
        let dlMetric = try #require(dashRecs.first { $0.kind == .metric && $0.row == 0 })
        #expect(dlMetric.text == "412.6 Mbps")
        #expect(dlMetric.flags == 1)
        #expect(dlMetric.progressPermille == 825)
        let dlSpark = try #require(dashRecs.first { $0.kind == .sparkline && $0.row == 0 })
        #expect(dlSpark.count == 3)
        #expect(dlSpark.sparklineValues == [0, 500, 1000])
        let ulMetric = try #require(dashRecs.first { $0.kind == .metric && $0.row == 1 })
        #expect(ulMetric.text == "94.2 Mbps")
        #expect(ulMetric.flags == 2)
        #expect(ulMetric.progressPermille == nil)

        // 2. Grid cellStyle=swatch + WCAG lightInk bit.
        let swatchQuery = """
            {"layout":{"kind":"grid","columns":6,"cellStyle":"swatch"},"rows":[
              {"id":"c1","title":"Navy","color":"#1e3a8a"},
              {"id":"c2","title":"Rose","color":"#fff1f2"}
            ]}
            """
        try core.testPluginFeed(plugin: "me/dash", kind: "query", json: swatchQuery)
        let q2 = try core.search("", scope: .plugin, limit: 10, plugin: "me/dash")
        let b2 = try await log.block(q2)
        let (swInfo, swRecs) = try core.blockLayout(queryNo: q2, blockNo: b2.blockNo)
        #expect(swInfo.kind == .grid)
        #expect(swInfo.cellSwatch)
        #expect(!swInfo.cellGlyph)
        let darkItem = try #require(swRecs.first { $0.kind == .item && $0.row == 0 })
        #expect(darkItem.imageRef == "#1E3A8A")
        #expect(darkItem.isLightInk)
        let lightItem = try #require(swRecs.first { $0.kind == .item && $0.row == 1 })
        #expect(lightItem.imageRef == "#FFF1F2")
        #expect(!lightItem.isLightInk)

        // 3. Grid cellStyle=glyph.
        let glyphQuery = """
            {"layout":{"kind":"grid","columns":6,"cellStyle":"glyph"},"rows":[
              {"id":"g1","title":"Command","glyph":"⌘"}
            ]}
            """
        try core.testPluginFeed(plugin: "me/dash", kind: "query", json: glyphQuery)
        let q3 = try core.search("", scope: .plugin, limit: 10, plugin: "me/dash")
        let b3 = try await log.block(q3)
        let (glInfo, glRecs) = try core.blockLayout(queryNo: q3, blockNo: b3.blockNo)
        #expect(glInfo.kind == .grid)
        #expect(glInfo.cellGlyph)
        #expect(!glInfo.cellSwatch)
        let glyphItem = try #require(glRecs.first { $0.kind == .item && $0.row == 0 })
        #expect(glyphItem.text == "⌘")
        #expect(glyphItem.imageRef.isEmpty)
    }
}
