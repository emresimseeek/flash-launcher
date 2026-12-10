namespace Flash.Kit.Display;

/// <summary>Brings an overlay up step by step (brushes, window, timer, hook) so a failure part way never
/// leaves a hook without its timer or a brush without its owner.</summary>
public static class OverlayStartup
{
    /// <summary>Runs <paramref name="steps"/> in order. At the first one that returns false, runs
    /// <paramref name="undo"/>, which must tear down whatever exists however far the steps got, and returns
    /// false; later steps never run.</summary>
    public static bool Run(Action undo, params ReadOnlySpan<Func<bool>> steps)
    {
        ArgumentNullException.ThrowIfNull(undo);
        foreach (var step in steps)
        {
            if (!step())
            {
                undo();
                return false;
            }
        }
        return true;
    }
}
