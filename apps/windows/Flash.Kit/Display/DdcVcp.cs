namespace Flash.Kit.Display;

/// <summary>
/// The DDC/CI numbers Monitor Brightness speaks: VCP code 0x10 (Luminance in the MCCS standard) read with
/// GetVCPFeatureAndVCPFeatureReply and written with SetVCPFeature. A monitor reports its own maximum (often
/// 100, sometimes another value), so the percent shown in Flash is scaled against that maximum both ways.
/// </summary>
public static class DdcVcp
{
    /// <summary>The MCCS VCP code for luminance (brightness).</summary>
    public const byte BrightnessCode = 0x10;

    /// <summary>The percent a raw reply of <paramref name="current"/> out of <paramref name="maximum"/> stands for
    /// (0..100); null when the monitor reported no usable range.</summary>
    public static int? ToPercent(uint current, uint maximum)
    {
        if (maximum == 0)
        {
            return null;
        }
        var clamped = Math.Min(current, maximum);
        return (int)Math.Round(clamped * 100.0 / maximum, MidpointRounding.AwayFromZero);
    }

    /// <summary>The raw value to write for <paramref name="percent"/> (clamped to 0..100) on a monitor whose
    /// maximum is <paramref name="maximum"/>.</summary>
    public static uint ToRaw(int percent, uint maximum)
    {
        var clamped = Math.Clamp(percent, 0, 100);
        return (uint)Math.Round(maximum * (clamped / 100.0), MidpointRounding.AwayFromZero);
    }
}
