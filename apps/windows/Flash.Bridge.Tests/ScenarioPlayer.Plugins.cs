using System.Text;
using Flash.Core;
using FlashCore = Flash.Core.Native.FlashCore;
using NativeMethods = Flash.Core.Native.NativeMethods;

namespace Flash.Bridge.Tests;

// The installed-plugin ops. No scenario starts a plugin process, so they run without Node.
internal sealed unsafe partial class ScenarioPlayer
{
    /// <summary>The state names the scenarios use for <c>plugin_list</c>, in <see cref="PluginState"/> order.</summary>
    private static readonly string[] _pluginStateNames =
    [
        "ready", "off", "crashed", "changed", "invalid", "no_node", "old_node", "needs_newer_flash", "no_build_for_os",
        "duplicate", "loading", "preparing", "no_box",
    ];

    private void PluginOp(Dictionary<string, object?> step, int l, long? rep)
    {
        var c = CoreOf(l);
        switch ((string)step["op"]!)
        {
            case "plugin_install":
                {
                    var name = step.GetValueOrDefault("fixture") as string ?? throw Fail("plugin_install needs fixture");
                    // Copied next to the test binary by the csproj, spelled with this OS's separators.
                    var folder = Path.Combine(Loader.Directory, "plugins", name);
                    CheckStatus(step, Call(() => c.InstallPlugin(folder)));
                    break;
                }

            case "plugin_install_box":
                {
                    var name = step.GetValueOrDefault("fixture") as string ?? throw Fail("plugin_install_box needs fixture");
                    var folder = Path.Combine(Loader.Directory, "plugins", name);
                    CheckStatus(step, Call(() => c.InstallBoxPlugin(folder)));
                    break;
                }

            case "scripts_install":
                {
                    var name = step.GetValueOrDefault("fixture") as string ?? throw Fail("scripts_install needs fixture");
                    var parts = name.Split('/');
                    var folder = Path.Combine([Loader.Directory, "scripts", .. parts]);
                    CheckStatus(step, Call(() => c.ScriptsInstall(folder)));
                    break;
                }

            case "plugin_remove":
                {
                    var id = Str(step["key"], rep);
                    CheckStatus(step, Call(() => c.RemovePlugin(id)));
                    break;
                }

            case "plugin_set_enabled":
                CheckStatus(step, SetPluginEnabled(l, Str(step["key"], rep), Str(step["value"], rep)));
                break;
            default:
                {
                    IReadOnlyList<InstalledPlugin> list = [];
                    CheckStatus(step, Call(() => list = c.Plugins()));
                    if (ExpectOf(step).GetValueOrDefault("plugins") is List<object?> want)
                    {
                        EqList(
                            "plugins",
                            list.Select(p => string.Join(" ", [
                                p.Id,
                                StateName(p.State),
                                .. p.IsRunning ? ["running"] : Array.Empty<string>(),
                                .. p.IsScripts ? ["scripts"] : Array.Empty<string>(),
                                .. p.IsBox ? ["box"] : Array.Empty<string>(),
                            ])),
                            want.Select(w => (List<object?>)w!).Select(r => string.Join(" ", [(string)r[0]!, (string)r[1]!, .. ((List<object?>)r[2]!).Cast<string>()])));
                    }

                    break;
                }
        }
    }

    private static string StateName(PluginState state) =>
        (uint)state < _pluginStateNames.Length ? _pluginStateNames[(int)state] : "unknown";

    /// <summary>0 and 1 go through the wrapper; any other number only the raw export can carry.</summary>
    private string SetPluginEnabled(int l, string id, string value)
    {
        var c = CoreOf(l);
        switch (value)
        {
            case "0":
                return Call(() => c.SetPluginEnabled(id, false));
            case "1":
                return Call(() => c.SetPluginEnabled(id, true));
            default:
                var enabled = uint.TryParse(value, out var n) ? n : throw Fail("plugin_set_enabled value is a number");
                var bytes = Encoding.UTF8.GetBytes(id);
                return WithHandle(l, h =>
                {
                    fixed (byte* p = bytes)
                    {
                        return Raw.Name(Raw.Done(NativeMethods.flash_plugin_set_enabled((FlashCore*)h, p, (nuint)bytes.Length, enabled, Raw.E)));
                    }
                });
        }
    }
}
