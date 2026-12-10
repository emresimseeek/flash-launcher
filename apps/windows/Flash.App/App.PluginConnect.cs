using Flash.Kit.Actions;
using Flash.Kit.Plugins;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>The launcher's Connect surface for plugins that need an account: its core calls and links.</summary>
public partial class App
{
    private void StartPluginConnect(ICoreClient client)
    {
        if (_window is null)
        {
            return;
        }
        var model = new PluginConnectModel(new CorePluginConnect(client), url => _ = ShellOpen(url.AbsoluteUri));
        _window.AttachConnect(new ConnectGlue(
            model,
            url => _ = ShellOpen(url.AbsoluteUri),
            plugin =>
            {
                ((IActionHost)this).HideForAction();
                ((IActionPerformers)this).OpenPluginSettings(plugin);
            }));
    }

    // The surface follows a grant only while the launcher shows it, as on the Mac.
    private void OnConnectOAuthChanged(string plugin)
    {
        if (_controller?.IsVisible == true)
        {
            _window?.OnPluginOAuthChanged(plugin);
        }
    }
}
