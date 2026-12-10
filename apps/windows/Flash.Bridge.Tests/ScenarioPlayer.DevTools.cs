using System.Globalization;
using Flash.Core;

namespace Flash.Bridge.Tests;

internal sealed partial class ScenarioPlayer
{
    private readonly byte[]?[] _randomKey = [null, null];

    private static byte[]? ParseRandomKey(string? hex)
    {
        if (string.IsNullOrEmpty(hex))
        {
            return null;
        }

        if (hex.Length != 64)
        {
            throw new InvalidOperationException($"random_key must be 64 hex chars, got {hex.Length}");
        }

        return Convert.FromHexString(hex);
    }

    private void OpColorPicked(
        Dictionary<string, object?> step,
        Dictionary<string, object?> expect,
        int l)
    {
        var hex = step.GetValueOrDefault("rgba") as string
            ?? throw Fail("color_picked needs rgba");
        var rgba = uint.Parse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        FlashAction action = default;
        var st = Call(() => action = CoreOf(l).ColorPicked(rgba));
        CheckStatus(step, st);
        if (st == "ok")
        {
            CheckAction(expect, action);
        }
    }
}
