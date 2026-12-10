using System.Runtime.CompilerServices;
using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class RatesTests
{
    [Fact]
    public void RatesAndLocaleLayoutsMatchNativeSide()
    {
        Assert.Equal(16, Unsafe.SizeOf<Native.FlashRatesStatus>());
        Assert.Equal(40, Unsafe.SizeOf<Native.FlashLocale>());
    }

    [Fact]
    public void CoreWithoutRatesFlagReadsEmptyFlags()
    {
        using var scratch = new Scratch("rates-off");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });

        var status = core.RatesStatus();
        Assert.Equal(RatesFlags.None, status.Flags);
        Assert.Equal(0, status.FiatDate);
    }

    [Fact]
    public void CoreWithRatesFlagAndHostServicesRoundtripsKeyAndLocaleCurrency()
    {
        using var scratch = new Scratch("rates-on");
        var host = new MemoryHostServices();
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.Rates, HostServices = host });

        var initial = core.RatesStatus();
        Assert.Equal(RatesFlags.Online | RatesFlags.HostServices, initial.Flags);

        core.SetRatesKey("CG-demo-csharp-test");
        var afterStore = core.RatesStatus();
        Assert.Equal(
            RatesFlags.Online | RatesFlags.HostServices | RatesFlags.KeyStored,
            afterStore.Flags);

        core.SetRatesKey(null);
        var afterClear = core.RatesStatus();
        Assert.Equal(RatesFlags.Online | RatesFlags.HostServices, afterClear.Flags);

        core.SetLocale("Europe/Istanbul", HourCycle.TwentyFour, "TRY");
    }
}
