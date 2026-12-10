using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class Pack16ETests
{
    private sealed class InMemoryHostServices : ICoreHostServices
    {
        private readonly object _gate = new();
        private readonly Dictionary<string, byte[]> _secrets = new(StringComparer.Ordinal);

        public byte[]? ReadSecret(string key)
        {
            lock (_gate)
            {
                return _secrets.TryGetValue(key, out var bytes) ? bytes.ToArray() : null;
            }
        }

        public void WriteSecret(string key, ReadOnlySpan<byte> value)
        {
            lock (_gate)
            {
                _secrets[key] = value.ToArray();
            }
        }

        public void DeleteSecret(string key)
        {
            lock (_gate)
            {
                _secrets.Remove(key);
            }
        }

        public string ReadProxySettings() => "";
    }

    [Fact]
    public void Pack16EConstantsMatchNativeSide()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG2_PACK16_E, (ulong)CoreFeatures2.Pack16E);
        Assert.Equal(8192UL, (ulong)CoreFeatures2.Pack16E);
        Assert.Equal((uint)FlashScope.ShortcutCheatsheet, (uint)SearchScope.ShortcutCheatsheet);
        Assert.Equal((uint)FlashScope.Otp, (uint)SearchScope.Otp);
        Assert.Equal(61u, (uint)SearchScope.ShortcutCheatsheet);
        Assert.Equal(62u, (uint)SearchScope.Otp);
        Assert.Equal(73, NativeMethods.FLASH_PLUGIN_SHORTCUT_CHEATSHEET);
        Assert.Equal(74, NativeMethods.FLASH_PLUGIN_OTP);
    }

    [Fact]
    public void ShortcutCheatsheetOtpAndFlagGatingRoundtrip()
    {
        using var dir = new Scratch("pack16e-bridge");
        var host = new InMemoryHostServices();
        var queue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = queue.Add,
            Features = CoreFeatures.MenuItems,
            Features2 = CoreFeatures2.Pack16E,
            HostServices = host,
        });

        // Shortcut Cheatsheet consumes SetMenuItems without new C exports.
        core.SetMenuItems("com.example.app", [
            new MenuItemRecord("m.0", "File", Flags: MenuItemFlags.Submenu),
            new MenuItemRecord("m.1", "Save", Shortcut: "Ctrl+S", Parent: 0),
            new MenuItemRecord("m.2", "Print", Parent: 0),
        ]);
        var qSheet = core.Search("ctrl s", scope: SearchScope.ShortcutCheatsheet);
        using (var bSheet = Block(queue, qSheet))
        {
            Assert.Equal(1, bSheet.Count);
            Assert.Equal("Save", bSheet.Record(0).Title);
            Assert.Equal("Ctrl+S", bSheet.Record(0).Accessory);
            var copyRes = core.Activate(qSheet, bSheet.BlockNo, 0, Pick.Alternate);
            Assert.Equal(Core.FlashActionKind.CopyText, copyRes.Kind);
            Assert.Equal("Ctrl+S", copyRes.Argument);
        }

        // OTP provisioning URI saves seed into HostServices only and copies concealed code.
        const string uri = "otpauth://totp/GitHub:dev@example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=GitHub";
        var qAdd = core.Search(uri, scope: SearchScope.Otp);
        using (var bAdd = Block(queue, qAdd))
        {
            Assert.Equal(1, bAdd.Count);
            var addRes = core.Activate(qAdd, bAdd.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.ShowMessage, addRes.Kind);
            Assert.Contains("Added 2FA account", addRes.Argument, StringComparison.Ordinal);
        }

        var qOtp = core.Search("github", scope: SearchScope.Otp);
        using (var bOtp = Block(queue, qOtp))
        {
            Assert.Equal(1, bOtp.Count);
            Assert.Equal("GitHub", bOtp.Record(0).Title);
            var copyOtp = core.Activate(qOtp, bOtp.BlockNo, 0, Pick.Primary);
            Assert.Equal(Core.FlashActionKind.CopyConcealed, copyOtp.Kind);
            Assert.Equal(6, copyOtp.Argument.Length);
        }

        // Feature flag off refuses both scopes.
        using var offDir = new Scratch("pack16e-bridge-off");
        var offQueue = new System.Collections.Concurrent.BlockingCollection<FlashEvent>();
        using var offCore = new Core.Core(new Core.CoreConfig
        {
            DataDir = offDir.Path,
            OnEvent = offQueue.Add,
            Features2 = CoreFeatures2.None,
        });
        foreach (var scope in new[] { SearchScope.ShortcutCheatsheet, SearchScope.Otp })
        {
            var ex = Assert.Throws<FlashException>(() => offCore.Search("", scope: scope));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
        }
    }

    private static ResultBlock Block(System.Collections.Concurrent.BlockingCollection<FlashEvent> queue, ulong queryNo)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline)
        {
            if (queue.TryTake(out var ev, TimeSpan.FromMilliseconds(200))
                && ev is ResultsEvent r
                && r.Block.QueryNo == queryNo)
            {
                return r.Block;
            }
        }
        throw new TimeoutException($"Timed out waiting for block of query {queryNo}");
    }
}
