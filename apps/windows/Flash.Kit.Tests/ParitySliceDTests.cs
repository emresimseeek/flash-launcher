using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Parity Slice D: Windows, WindowLayouts, OpenWindows, Processes,
/// AudioDevices, Timers, SelectedText, Monitor, IpAddresses, Bluetooth, and Wifi.
/// </summary>
public sealed class ParitySliceDTests
{
    private static Flash.Core.Core StartRealCore(string dataDir)
    {
        var start = CoreStart.Open(
            dataDir,
            ev =>
            {
                if (ev is ResultsEvent r)
                {
                    r.Block.Dispose();
                }
            },
            null,
            SecretVault.InMemory());
        Assert.NotNull(start.Core);
        return start.Core!;
    }

    [Fact]
    public void CoreStartEnablesSliceDCommandsAndAllHaveRowGlyphs()
    {
        using var scratch = new Scratch("parity-d-cmds");
        using var core = StartRealCore(scratch.Path);
        var keys = core.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);

        Assert.Contains("processes.kill", keys);
        Assert.Contains("audio.output", keys);
        Assert.Contains("audio.input", keys);
        Assert.Contains("timers.show", keys);
        Assert.Contains("text.selection", keys);
        Assert.Contains("navigation.switch_windows", keys);
        Assert.Contains("system.monitor", keys);
        Assert.Contains("network.ip", keys);
        Assert.Contains("bluetooth.devices", keys);
        Assert.Contains("wifi.networks", keys);
        Assert.Contains("wifi.toggle", keys);

        foreach (var key in keys)
        {
            Assert.True(RowGlyphs.ByIconKey.ContainsKey(key), $"missing RowGlyphs entry for {key}");
        }
    }

    [Fact]
    public void ActionExecutorRoutesAllSliceDScopesAndActions()
    {
        var host = new ScopeHost();
        var performers = new RecordingPerformers();
        var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());

        foreach (var name in new[] { "processes", "audio_output", "audio_input", "timers", "text", "open_windows", "monitor", "ip_addresses", "bluetooth", "wifi" })
        {
            executor.Perform(new FlashAction(FlashActionKind.ShowList, name), ActionOrigin.Panel);
        }

        Assert.Equal(
            ["Processes", "AudioOutput", "AudioInput", "Timers", "Text", "OpenWindows", "Monitor", "IpAddresses", "Bluetooth", "Wifi"],
            host.Scopes);

        executor.Perform(new FlashAction(FlashActionKind.QuitProcess, "42.1"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ForceQuitProcess, "42.1"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.SetAudioDevice, "output\ndev-1"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.TimersChanged, ""), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.Window, "left_half"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.WindowLayout, "7"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.FocusWindow, "win-tok"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.SetBluetoothConnection, "connect\nAA:BB"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.JoinWifiNetwork, "HomeNet"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.AllowWifiNames, ""), ActionOrigin.Panel);

        Assert.Contains("end:42.1:0", performers.Calls);
        Assert.Contains("end:42.1:1", performers.Calls);
        Assert.Contains("audio:output:dev-1", performers.Calls);
        Assert.Contains("timers-changed", performers.Calls);
        Assert.Contains("window:left_half", performers.Calls);
        Assert.Contains("layout:7", performers.Calls);
        Assert.Contains("focus:win-tok", performers.Calls);
        Assert.Contains("bt:1:AA:BB", performers.Calls);
        Assert.Contains("wifi:HomeNet", performers.Calls);
        Assert.Contains("wifi-allow", performers.Calls);
    }

    [Fact]
    public void SystemCommandRunnerRoutesWifiToggle()
    {
        var api = new WifiSystemApi();
        var runner = new SystemCommandRunner(api, work => work(), ui => ui());
        string? err = "unset";
        runner.Run("wifi_toggle", e => err = e);
        Assert.Null(err);
        Assert.Equal(1, api.WifiToggles);
    }

    private sealed class ScopeHost : IActionHost
    {
        public List<string> Scopes { get; } = [];

        public bool PanelHasForeground => true;

        public void HideForAction() { }

        public void ShowClipboardScope(bool openPanel) => Scopes.Add("Clipboard");

        public void ShowScope(SearchScope scope, bool openPanel) => Scopes.Add(scope.ToString());

        public void ReShowWithMessage(string line) { }

        public void HideReShown() { }

        public void SetActionStatus(string? line) { }
    }

    private sealed class RecordingPerformers : IActionPerformers
    {
        public List<string> Calls { get; } = [];

        public void OpenApp(string id) { }

        public string? OpenFile(string path) => null;

        public string? RevealFile(string path) => null;

        public bool OpenUrl(Uri url) => true;

        public void CopyText(string text, Action<string?> done) => done(null);

        public void CopyConcealed(string text, Action<string?> done) => done(null);

        public void PasteText(string text, Action<string?> done) => done(null);

        public void PasteCalcResult(string text, Action<string?> done) => done(null);

        public void PasteClip(string id, Action<string?> done) => done(null);

        public void CopyClip(string id, Action<string?> done) => done(null);

        public void OpenSettings() { }

        public void ShowWhatsNew() { }

        public void Quit() { }

        public void ReloadApps() { }

        public string? EndProcess(string id, bool force)
        {
            Calls.Add($"end:{id}:{(force ? 1 : 0)}");
            return null;
        }

        public string? SetAudioDevice(string direction, string uid)
        {
            Calls.Add($"audio:{direction}:{uid}");
            return null;
        }

        public void TimersChanged() => Calls.Add("timers-changed");

        public string? PlaceWindow(string command)
        {
            Calls.Add($"window:{command}");
            return null;
        }

        public string? ApplyWindowLayout(string id)
        {
            Calls.Add($"layout:{id}");
            return null;
        }

        public string? FocusWindow(string token)
        {
            Calls.Add($"focus:{token}");
            return null;
        }

        public string? SetBluetoothConnection(bool connect, string address)
        {
            Calls.Add($"bt:{(connect ? 1 : 0)}:{address}");
            return null;
        }

        public string? JoinWifiNetwork(string ssid)
        {
            Calls.Add($"wifi:{ssid}");
            return null;
        }

        public string? AllowWifiNames()
        {
            Calls.Add("wifi-allow");
            return null;
        }
    }

    private sealed class WifiSystemApi : ISystemApi
    {
        public int WifiToggles { get; private set; }

        public int LockWorkStation() => 0;

        public bool IsModernStandby() => false;

        public (int Error, IDisposable? Restore) EnableShutdownPrivilege() => (0, null);

        public int Suspend() => 0;

        public int ExitWindows(uint flags, uint reason) => 0;

        public void GrantOwnerForeground() { }

        public int EmptyRecycleBin(uint flags) => 0;

        public void StartScreenSaver() { }

        public void TurnOffDisplays() { }

        public string? ToggleWifi()
        {
            WifiToggles++;
            return null;
        }
    }
}
