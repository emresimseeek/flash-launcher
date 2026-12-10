using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.Secrets;

namespace Flash.Kit.Tests;

/// <summary>
/// The Windows app has the Mini Browser, so the core it starts must answer a plugin's link that asks for the
/// panel with the web panel's route, carrying the address.
/// </summary>
public sealed class WebPanelDefaultTests
{
    [Fact]
    public void APanelLinkOpensTheWebPanelWithTheAppsDefaultFeatures()
    {
        Assert.True(CoreStart.DefaultFeatures.HasFlag(CoreFeatures.WebPanel));
        using var scratch = new Scratch("win-open-url");
        var pluginDir = Path.Combine(scratch.Path, "links-plugin");
        Directory.CreateDirectory(pluginDir);
        File.WriteAllText(
            Path.Combine(pluginDir, "plugin.json"),
            """
            {
              "id": "me/links",
              "name": "Links",
              "version": "1.0.0",
              "description": "Test links plugin",
              "author": "Test",
              "api": "1.0",
              "keyword": "ln",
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
        using var events = new EventQueue();
        var start = CoreStart.Open(Path.Combine(scratch.Path, "data"), events.Add, null, SecretVault.InMemory());
        Assert.NotNull(start.Core);
        using var core = start.Core!;
        core.InstallPlugin(pluginDir);
        core.TestPluginFeed(
            "me/links",
            "query",
            """{"rows":[{"id":"r1","title":"Docs","actions":[{"kind":"openUrl","title":"Open","url":"https://example.com/docs","target":"panel"}]}]}""");

        var queryNo = core.Search("", SearchScope.Plugin, limit: 10, plugin: "me/links");
        using var block = events.Block(queryNo);
        Assert.Equal(1, block.Count);
        var action = core.Activate(queryNo, block.BlockNo, 0, Pick.Primary);

        Assert.Equal(new FlashAction(FlashActionKind.OpenWebPanel, "https://example.com/docs"), action);
    }
}
