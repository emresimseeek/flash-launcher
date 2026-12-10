using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

internal sealed class MemoryHostServices : ICoreHostServices
{
    public ConcurrentDictionary<string, byte[]> Secrets { get; } = new();
    public string ProxyText { get; set; } = string.Empty;

    public byte[]? ReadSecret(string key) =>
        Secrets.TryGetValue(key, out var data) ? data : null;

    public void WriteSecret(string key, ReadOnlySpan<byte> value) =>
        Secrets[key] = value.ToArray();

    public void DeleteSecret(string key) =>
        Secrets.TryRemove(key, out _);

    public string ReadProxySettings() => ProxyText;
}

public sealed class AccountTests
{
    [Fact]
    public void AccountLayoutsMatchNativeSide()
    {
        Assert.Equal(48, Unsafe.SizeOf<Native.FlashHostServices>());
        Assert.Equal(8, Unsafe.SizeOf<Native.FlashAccountChange>());
        Assert.Equal(128, Unsafe.SizeOf<Native.FlashAccountRecord>());
        Assert.Equal(72, Unsafe.SizeOf<Native.FlashSyncRecord>());
        Assert.Equal(64, Unsafe.SizeOf<Native.FlashSyncConflictRecord>());
    }

    [Fact]
    public void FreshCoreWithHostServicesReadsSignedOutAndPassesRoundtrip()
    {
        using var scratch = new Scratch("account-roundtrip");
        var host = new MemoryHostServices { ProxyText = "https=proxy.local:8080\n" };
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, HostServices = host });

        var rec = core.Account();
        Assert.Equal(AccountState.SignedOut, rec.State);
        Assert.Equal(AccountReason.None, rec.Reason);
        Assert.Equal(AccountFlags.None, rec.Flags);

        core.TestHostServicesRoundtrip();
        Assert.Empty(host.Secrets);
    }

    [Fact]
    public void CoreWithoutHostServicesReturnsNotFound()
    {
        using var scratch = new Scratch("account-no-host");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });

        var ex = Assert.Throws<FlashException>(() => { _ = core.Account(); });
        Assert.Equal(FlashErrorKind.NotFound, ex.Kind);
    }

    [Fact]
    public void CoreWithSyncFlagReadsInitialSyncStateAndEmptyConflicts()
    {
        using var scratch = new Scratch("sync-bridge");
        var host = new MemoryHostServices();
        var key = new byte[32];
        Array.Fill(key, (byte)0x42);
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.Sync, RandomKey = key, HostServices = host });

        var rec = core.Sync();
        Assert.Equal(SyncState.Off, rec.State);
        Assert.Equal(SyncReason.None, rec.Reason);
        Assert.False(rec.Flags.HasFlag(SyncFlags.Enabled));
        Assert.True(rec.Flags.HasFlag(SyncFlags.Settings));
        Assert.Equal(5_000u, rec.ItemsLimit);

        Assert.Empty(core.SyncConflicts());
        core.RequestSync(SyncRequest.Shown);
        core.RequestSync(SyncRequest.Now);
    }
}
