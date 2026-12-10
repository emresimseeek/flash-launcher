using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Core;

namespace Flash.Bridge.Tests;

public sealed class PasswordsTests
{
    [Fact]
    public unsafe void NativeStructSizesMatchHeader()
    {
        Assert.Equal(56, sizeof(FlashSecretReady));
        Assert.Equal(40, sizeof(FlashVaultState));
        Assert.Equal(26, (int)FlashRecordKind.PasswordItem);
    }

    [Fact]
    public void PasswordCallsAreRefusedWithoutFeatureBits()
    {
        using var dir = new Scratch("bridge_passwords_no_bits");
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = _ => { } });

        var fetchEx = Assert.Throws<FlashException>(() => core.FetchSecret("1"));
        Assert.Equal(FlashErrorKind.InvalidArgument, fetchEx.Kind);

        var unlockEx = Assert.Throws<FlashException>(() => core.UnlockPasswords("pw"u8));
        Assert.Equal(FlashErrorKind.InvalidArgument, unlockEx.Kind);

        var lockEx = Assert.Throws<FlashException>(() => core.LockPasswords());
        Assert.Equal(FlashErrorKind.InvalidArgument, lockEx.Kind);

        var expireEx = Assert.Throws<FlashException>(() => core.ExpirePasswords());
        Assert.Equal(FlashErrorKind.InvalidArgument, expireEx.Kind);
    }
}
