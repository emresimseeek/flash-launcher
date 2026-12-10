using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class PluginPagesTests
{
    [Fact]
    public void PagesHelpAndFormValidationRoundTripThroughCSharpWrapper()
    {
        using var scratch = new Scratch("cs-pages");
        var pluginDir = Path.Combine(scratch.Path, "views-plugin");
        Directory.CreateDirectory(pluginDir);
        File.WriteAllText(
            Path.Combine(pluginDir, "plugin.json"),
            """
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
            """);
        File.WriteAllText(
            Path.Combine(pluginDir, "main.mjs"),
            """
            export default {
              query(_text, ctx) {
                return new Promise((_resolve, reject) => {
                  ctx.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
                });
              },
            };
            """);
        File.WriteAllText(Path.Combine(pluginDir, "help.md"), "# Setup\n\nEnter your **token**.\n");

        using var core = new Flash.Core.Core(new CoreConfig { DataDir = Path.Combine(scratch.Path, "data"), OnEvent = _ => { }, PluginViews = true });
        core.InstallPlugin(pluginDir);

        var help = core.PluginHelp("me/views");
        Assert.Contains(help, r => r.Block == 4 && r.Text == "Setup");
        Assert.Contains(help, r => (r.Style & 1) != 0 && r.Text == "token");

        var formPush =
            """{"then":{"kind":"push","view":{"kind":"form","id":"f1","title":"New Item","fields":[{"kind":"text","id":"title","title":"Title","required":true}]}}}""";
        core.TestPluginFeed("me/views", "action", formPush);

        var payload = core.PageGet("me/views", 1);
        Assert.Equal(PageKind.Form, payload.Info.Kind);
        Assert.Equal(1u, payload.Info.Depth);
        Assert.Contains(payload.Form, r => r.Kind == 3 && r.Id == "title");

        core.FormSubmit("me/views", 1, new Dictionary<string, string> { ["title"] = "" });
        var state = core.PageState("me/views", 1);
        Assert.Contains(state, r => r.Kind == 1 && r.FieldNo == 0 && r.Text == "Required");

        Assert.Equal(0u, core.PageClose("me/views", 1));
    }

    [Fact]
    public void Api113DashboardHeroMetricsSparklineAndGridCellStylesRoundTrip()
    {
        using var scratch = new Scratch("cs-pages-v113");
        var pluginDir = Path.Combine(scratch.Path, "dash-plugin");
        Directory.CreateDirectory(pluginDir);
        File.WriteAllText(
            Path.Combine(pluginDir, "plugin.json"),
            """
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
            """);
        File.WriteAllText(
            Path.Combine(pluginDir, "main.mjs"),
            """
            export default {
              query(_text, ctx) {
                return new Promise((_resolve, reject) => {
                  ctx.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
                });
              },
            };
            """);

        using var events = new CoreEvents();
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = Path.Combine(scratch.Path, "data"),
            OnEvent = events.Add,
            PluginViews = true,
            Features2 = CoreFeatures2.PluginRichUi,
        });
        core.InstallPlugin(pluginDir);

        static ulong WaitBlockNo(CoreEvents ev, ulong queryNo)
        {
            var hit = ev.Next<ResultsEvent>(TimeSpan.FromSeconds(5), r => r.Block.QueryNo == queryNo);
            Assert.NotNull(hit);
            using var block = hit.Block;
            return block.BlockNo;
        }

        // 1. Dashboard + Hero + Metric + Sparkline.
        var dashQuery =
            """{"layout":{"kind":"dashboard","columns":3},"hero":"dl","rows":[{"id":"dl","title":"Download","metric":{"value":"412.6 Mbps","progress":0.825,"tone":"accent","series":[10,20,30]}},{"id":"ul","title":"Upload","metric":{"value":"94.2 Mbps","tone":"success"}}]}""";
        core.TestPluginFeed("me/dash", "query", dashQuery);
        var q1 = core.Search("", SearchScope.Plugin, limit: 10, plugin: "me/dash");
        var b1 = WaitBlockNo(events, q1);
        var (dashInfo, dashRecs) = core.BlockLayout(q1, b1);
        Assert.Equal(BlockLayoutKind.Dashboard, dashInfo.Kind);
        Assert.Equal(3u, dashInfo.Columns);
        Assert.Contains(dashRecs, r => r.Kind == LayoutRecordKind.Hero && r.Row == 0);
        var dlMetric = Assert.Single(dashRecs, r => r.Kind == LayoutRecordKind.Metric && r.Row == 0);
        Assert.Equal("412.6 Mbps", dlMetric.Text);
        Assert.Equal(1u, dlMetric.Flags);
        Assert.Equal(825u, dlMetric.ProgressPermille);
        var dlSpark = Assert.Single(dashRecs, r => r.Kind == LayoutRecordKind.Sparkline && r.Row == 0);
        Assert.Equal(3u, dlSpark.Count);
        Assert.Equal(new ushort[] { 0, 500, 1000 }, dlSpark.SparklineValues);
        var ulMetric = Assert.Single(dashRecs, r => r.Kind == LayoutRecordKind.Metric && r.Row == 1);
        Assert.Equal("94.2 Mbps", ulMetric.Text);
        Assert.Equal(2u, ulMetric.Flags);
        Assert.Null(ulMetric.ProgressPermille);

        // 2. Grid cellStyle=swatch + WCAG lightInk bit.
        var swatchQuery =
            """{"layout":{"kind":"grid","columns":6,"cellStyle":"swatch"},"rows":[{"id":"c1","title":"Navy","color":"#1e3a8a"},{"id":"c2","title":"Rose","color":"#fff1f2"}]}""";
        core.TestPluginFeed("me/dash", "query", swatchQuery);
        var q2 = core.Search("", SearchScope.Plugin, limit: 10, plugin: "me/dash");
        var b2 = WaitBlockNo(events, q2);
        var (swInfo, swRecs) = core.BlockLayout(q2, b2);
        Assert.Equal(BlockLayoutKind.Grid, swInfo.Kind);
        Assert.True(swInfo.CellSwatch);
        Assert.False(swInfo.CellGlyph);
        var darkItem = Assert.Single(swRecs, r => r.Kind == LayoutRecordKind.Item && r.Row == 0);
        Assert.Equal("#1E3A8A", darkItem.ImageRef);
        Assert.True(darkItem.IsLightInk);
        var lightItem = Assert.Single(swRecs, r => r.Kind == LayoutRecordKind.Item && r.Row == 1);
        Assert.Equal("#FFF1F2", lightItem.ImageRef);
        Assert.False(lightItem.IsLightInk);

        // 3. Grid cellStyle=glyph.
        var glyphQuery =
            """{"layout":{"kind":"grid","columns":6,"cellStyle":"glyph"},"rows":[{"id":"g1","title":"Command","glyph":"⌘"}]}""";
        core.TestPluginFeed("me/dash", "query", glyphQuery);
        var q3 = core.Search("", SearchScope.Plugin, limit: 10, plugin: "me/dash");
        var b3 = WaitBlockNo(events, q3);
        var (glInfo, glRecs) = core.BlockLayout(q3, b3);
        Assert.Equal(BlockLayoutKind.Grid, glInfo.Kind);
        Assert.True(glInfo.CellGlyph);
        Assert.False(glInfo.CellSwatch);
        var glyphItem = Assert.Single(glRecs, r => r.Kind == LayoutRecordKind.Item && r.Row == 0);
        Assert.Equal("⌘", glyphItem.Text);
        Assert.Equal("", glyphItem.ImageRef);
    }

    [Fact]
    public void APushedListPageKeepsItsDashboardLayoutAndHeroInThePageScope()
    {
        using var scratch = new Scratch("cs-pages-list-layout");
        var pluginDir = Path.Combine(scratch.Path, "page-plugin");
        Directory.CreateDirectory(pluginDir);
        File.WriteAllText(
            Path.Combine(pluginDir, "plugin.json"),
            """
            {
              "id": "me/pages",
              "name": "Pages",
              "version": "1.0.0",
              "description": "Pushed list page test plugin",
              "author": "Test",
              "api": "1.0",
              "keyword": "pg",
              "runtime": "node",
              "main": "main.mjs"
            }
            """);
        File.WriteAllText(
            Path.Combine(pluginDir, "main.mjs"),
            """
            export default {
              query(_text, ctx) {
                return new Promise((_resolve, reject) => {
                  ctx.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
                });
              },
            };
            """);

        using var events = new CoreEvents();
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = Path.Combine(scratch.Path, "data"),
            OnEvent = events.Add,
            PluginViews = true,
            Features2 = CoreFeatures2.PluginRichUi,
        });
        core.InstallPlugin(pluginDir);

        var listPush =
            """{"then":{"kind":"push","view":{"kind":"list","id":"sub","title":"Sub","layout":{"kind":"dashboard","columns":2},"hero":"now","rows":[{"id":"now","title":"Now","metric":{"value":"21 C"}},{"id":"later","title":"Later"}]}}}""";
        core.TestPluginFeed("me/pages", "action", listPush);
        Assert.Equal(PageKind.List, core.PageGet("me/pages", 1).Info.Kind);

        var queryNo = core.Search("", SearchScope.PluginPage, limit: 10, plugin: "me/pages");
        var hit = events.Next<ResultsEvent>(TimeSpan.FromSeconds(5), r => r.Block.QueryNo == queryNo);
        Assert.NotNull(hit);
        using var block = hit.Block;
        Assert.Equal(2, block.Count);

        var (info, records) = core.BlockLayout(queryNo, block.BlockNo);
        Assert.Equal(BlockLayoutKind.Dashboard, info.Kind);
        Assert.Equal(2u, info.Columns);
        Assert.Contains(records, r => r.Kind == LayoutRecordKind.Hero && r.Row == 0);

        Assert.Equal(0u, core.PageClose("me/pages", 1));
    }
}
