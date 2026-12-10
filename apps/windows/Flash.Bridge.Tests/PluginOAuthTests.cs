using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Core;

namespace Flash.Bridge.Tests;

public sealed class PluginOAuthTests
{
    [Fact]
    public unsafe void LayoutAndConstantsMatchNative()
    {
        Assert.Equal((ulong)CoreFeatures.PluginOAuth, NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_OAUTH);
        Assert.Equal(80, sizeof(FlashOAuthGrantRecord));
        Assert.Equal(20u, (uint)FlashEventKind.OauthChanged);
        Assert.Equal(39u, (uint)FlashListKind.PluginOauth);
        Assert.Equal(21u, (uint)ReviewPart.SignIn);
        Assert.Equal((uint)ReviewPart.SignIn, (uint)FlashReviewPart.SignIn);
        Assert.Equal(22u, (uint)ReviewPart.Measure);
        Assert.Equal((uint)ReviewPart.Measure, (uint)FlashReviewPart.Measure);
        Assert.Equal(2048u, NativeMethods.FLASH_PLUGIN_FLAG_SIGN_IN);
        Assert.Equal((uint)OAuthFlags.DevelopmentRegistration, NativeMethods.FLASH_OAUTH_FLAG_DEVELOPMENT_REGISTRATION);
        Assert.Equal((uint)OAuthFlags.ThroughFlashServer, NativeMethods.FLASH_OAUTH_FLAG_THROUGH_FLASH_SERVER);
        Assert.Equal((uint)OAuthFlags.UserClientId, NativeMethods.FLASH_OAUTH_FLAG_USER_CLIENT_ID);
        Assert.Equal((uint)OAuthFlags.DeviceFlow, NativeMethods.FLASH_OAUTH_FLAG_DEVICE_FLOW);
        Assert.Equal((uint)OAuthFlags.ScopesPartial, NativeMethods.FLASH_OAUTH_FLAG_SCOPES_PARTIAL);
        Assert.Equal((uint)OAuthFlags.RevokeUnreached, NativeMethods.FLASH_OAUTH_FLAG_REVOKE_UNREACHED);
    }

    [Fact]
    public void PluginOAuthGetReturnsNotFoundWithoutFeatureOrPlugin()
    {
        using var dir = new Scratch("plugin_oauth_not_found");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.PluginOAuth });
        var ex = Assert.Throws<FlashException>(() => core.PluginOAuth("acme/missing"));
        Assert.Equal(FlashErrorKind.NotFound, ex.Kind);
    }

    [Fact]
    public void OAuthChangedEventIsDeliveredForPlugin()
    {
        using var data = new Scratch("plugin_oauth_event_data");
        using var plugins = new Scratch("plugin_oauth_event_plugins");
        var pluginDir = Path.Combine(plugins.Path, "acme_oauth");
        Directory.CreateDirectory(pluginDir);
        File.WriteAllText(Path.Combine(pluginDir, "index.mjs"), "export default {};\n");
        File.WriteAllText(
            Path.Combine(pluginDir, "plugin.json"),
            """
            {
              "id": "acme/oauth",
              "name": "Acme OAuth",
              "version": "1.0.0",
              "description": "Custom OAuth fixture",
              "author": "Acme",
              "api": "1.0",
              "runtime": "node",
              "main": "index.mjs",
              "permissions": {
                "network": ["auth.example.com"]
              },
              "oauth": {
                "registration": "custom",
                "scopes": ["read"],
                "required": true,
                "clientIdSetting": "client_id",
                "custom": {
                  "authorize": "https://auth.example.com/authorize",
                  "token": "https://auth.example.com/token"
                }
              },
              "settings": [
                {
                  "key": "client_id",
                  "title": "Client ID",
                  "type": "text",
                  "required": true
                }
              ]
            }
            """);

        using var received = new ManualResetEventSlim(false);
        string? changedPlugin = null;
        var host = new MemoryHostServices();
        using var core = new FlashCore(new CoreConfig
        {
            DataDir = data.Path,
            OnEvent = ev =>
            {
                if (ev is OAuthChangedEvent oauth)
                {
                    changedPlugin = oauth.Plugin;
                    received.Set();
                }
            },
            Features = CoreFeatures.PluginOAuth,
            HostServices = host,
        });

        core.InstallPlugin(pluginDir);
        core.SignInPlugin("acme/oauth");

        Assert.True(
            received.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken),
            "timed out waiting for OAuthChangedEvent");
        Assert.Equal("acme/oauth", changedPlugin);
    }
}
