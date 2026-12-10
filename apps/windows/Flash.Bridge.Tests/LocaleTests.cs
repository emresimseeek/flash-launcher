using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class LocaleTests
{
    [Fact]
    public unsafe void FlashLocaleLayoutIs40Bytes()
    {
        Assert.Equal(40, sizeof(FlashLocale));
        Assert.Equal(NativeMethods.FLASH_LOCALE_V2_SIZE, (uint)sizeof(FlashLocale));
    }

    [Fact]
    public void SetLocaleRoundTripsAndValidates()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = SettingsTests.TempDir("cs-locale"), OnEvent = _ => { } });
        core.SetLocale("Europe/Istanbul", HourCycle.TwentyFour);
        core.SetLocale(null, HourCycle.Twelve);
        core.SetLocale("Mars/Olympus_Mons", HourCycle.Unknown);

        var ex = Assert.Throws<FlashException>(() => core.SetLocale(new string('a', 65), HourCycle.TwentyFour));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
    }
}
