using Flash.Kit.Display;
using Windows.Devices.Power;
using Windows.System.Power;
using Windows.Win32;
using Windows.Win32.System.Power;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT <see cref="Battery.AggregateBattery"/> telemetry reader with CsWin32
/// <c>PInvoke.GetSystemPowerStatus</c> fallback. Zero hand-written P/Invoke, zero WMI, zero reflection.
/// </summary>
internal sealed partial class WinRtBatteryHealthDriver : IBatteryHealthDriver
{
    private const byte BatteryFlagNoSystemBattery = 128;
    private const byte BatteryFlagCharging = 8;
    private const byte AcLineOnline = 1;

    /// <inheritdoc />
    public BatteryReading ReadBattery()
    {
        var hasSysPower = TryReadSystemPowerStatus(out var sysStatus);
        var acOnline = hasSysPower && sysStatus.ACLineStatus == AcLineOnline;

        try
        {
            var report = Battery.AggregateBattery.GetReport();
            if (report is not null && report.Status != BatteryStatus.NotPresent)
            {
                var designMwh = report.DesignCapacityInMilliwattHours;
                var fullMwh = report.FullChargeCapacityInMilliwattHours;
                var remMwh = report.RemainingCapacityInMilliwattHours;
                var rateMw = report.ChargeRateInMilliwatts;

                var currentPct = ComputePercent(remMwh, fullMwh, hasSysPower ? sysStatus.BatteryLifePercent : (byte)255);
                var maxCapPct = (designMwh is > 0 && fullMwh is > 0)
                    ? Math.Clamp((int)Math.Round(fullMwh.Value * 100.0 / designMwh.Value), 0, 100)
                    : (int?)null;

                var isCharging = report.Status == BatteryStatus.Charging
                    || (hasSysPower && (sysStatus.BatteryFlag & BatteryFlagCharging) != 0);
                var isPluggedIn = acOnline || isCharging || report.Status == BatteryStatus.Idle;
                var watts = rateMw is { } r ? Math.Round(r / 1000.0, 1) : (double?)null;
                var minutes = ComputeMinutesRemaining(remMwh, fullMwh, rateMw, isCharging, hasSysPower ? sysStatus.BatteryLifeTime : uint.MaxValue);

                return new BatteryReading(
                    HasBattery: true,
                    CurrentPercent: currentPct,
                    IsCharging: isCharging,
                    IsPluggedIn: isPluggedIn,
                    MaxCapacityPercent: maxCapPct,
                    DesignCapacityMwh: designMwh,
                    FullChargeCapacityMwh: fullMwh,
                    Watts: watts,
                    MinutesRemaining: minutes);
            }
        }
        catch
        {
            // Fall through to GetSystemPowerStatus fallback below.
        }

        if (!hasSysPower || (sysStatus.BatteryFlag & BatteryFlagNoSystemBattery) != 0 || sysStatus.BatteryLifePercent > 100)
        {
            return BatteryReading.DesktopAcPower();
        }

        var fallbackCharging = (sysStatus.BatteryFlag & BatteryFlagCharging) != 0;
        var fallbackMinutes = sysStatus.BatteryLifeTime != uint.MaxValue && sysStatus.BatteryLifeTime > 0
            ? (int)(sysStatus.BatteryLifeTime / 60u)
            : (int?)null;

        return new BatteryReading(
            HasBattery: true,
            CurrentPercent: Math.Clamp((int)sysStatus.BatteryLifePercent, 0, 100),
            IsCharging: fallbackCharging,
            IsPluggedIn: acOnline || fallbackCharging,
            MaxCapacityPercent: null,
            DesignCapacityMwh: null,
            FullChargeCapacityMwh: null,
            Watts: null,
            MinutesRemaining: fallbackMinutes);
    }

    private static bool TryReadSystemPowerStatus(out SYSTEM_POWER_STATUS status)
    {
        try
        {
            return PInvoke.GetSystemPowerStatus(out status);
        }
        catch
        {
            status = default;
            return false;
        }
    }

    private static int ComputePercent(int? remainingMwh, int? fullMwh, byte fallbackPct)
    {
        if (remainingMwh is >= 0 && fullMwh is > 0)
        {
            return Math.Clamp((int)Math.Round(remainingMwh.Value * 100.0 / fullMwh.Value), 0, 100);
        }
        return fallbackPct <= 100 ? fallbackPct : 0;
    }

    private static int? ComputeMinutesRemaining(
        int? remainingMwh,
        int? fullMwh,
        int? rateMw,
        bool isCharging,
        uint sysBatteryLifeSeconds)
    {
        if (rateMw is { } r && Math.Abs(r) >= 100)
        {
            if (isCharging && fullMwh is > 0 && remainingMwh is >= 0 && fullMwh.Value > remainingMwh.Value && r > 0)
            {
                var toFullMwh = fullMwh.Value - remainingMwh.Value;
                return Math.Max(1, (int)Math.Round(toFullMwh * 60.0 / r));
            }
            if (!isCharging && remainingMwh is > 0 && r < 0)
            {
                return Math.Max(1, (int)Math.Round(remainingMwh.Value * 60.0 / Math.Abs(r)));
            }
        }

        if (!isCharging && sysBatteryLifeSeconds != uint.MaxValue && sysBatteryLifeSeconds > 0)
        {
            return Math.Max(1, (int)(sysBatteryLifeSeconds / 60u));
        }

        return null;
    }
}
