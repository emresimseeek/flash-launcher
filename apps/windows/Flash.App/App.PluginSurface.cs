using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.App;

public partial class App
{
    // A plugin's own rows, pushed list pages and document pages; a plugin row in the root search is not one.
    bool IActionHost.InPluginSurface => _session is { InPluginScope: true } || _pluginPage is { IsOpen: true };

    // The plugin toast slot overlays every surface, so the line shows over a list, a grid and a document alike.
    void IActionHost.ShowPanelToast(string line, bool failed) =>
        _pluginToast?.Show(new PluginToastEvent(
            _session?.PluginId ?? "",
            "flash.copy",
            failed ? PluginToastStyle.Failure : PluginToastStyle.Success,
            false,
            line,
            "",
            ""));
}
