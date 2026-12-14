using Flash.Design;

namespace Flash.Kit.DesktopShell;

/// <summary>The dock's frame-stepping maths: an exponential approach that closes a fixed share of the distance in
/// each half-life whatever the frame rate, and a ballistic launch bounce.</summary>
public static class DockMotion
{
    /// <summary>A value this close to its target has arrived and snaps there, so the frame clock can stop.</summary>
    public const double Epsilon = 0.0015;

    /// <summary><paramref name="value"/> moved toward <paramref name="target"/> over <paramref name="dt"/> seconds:
    /// half the remaining distance every <paramref name="halfLife"/> seconds, snapping once within
    /// <see cref="Epsilon"/> of the target's size (critically damped, never overshoots).</summary>
    public static double Approach(double value, double target, double dt, double halfLife)
    {
        if (!double.IsFinite(value))
        {
            return target;
        }
        if (dt <= 0)
        {
            return value;
        }
        var next = halfLife <= 0 ? target : target + ((value - target) * Math.Pow(2, -dt / halfLife));
        return Settled(next, target) ? target : next;
    }

    /// <summary>Whether <paramref name="value"/> is close enough to <paramref name="target"/> to stop.</summary>
    public static bool Settled(double value, double target) =>
        Math.Abs(value - target) <= Epsilon * Math.Max(1.0, Math.Abs(target));

    /// <summary>The height (0 to 1) of a bounce <paramref name="t"/> seconds in: <paramref name="arcs"/> parabolic
    /// arcs, each <see cref="FlashTokens.Dock.BounceRestitution"/> as high as the one before and lasting the square root of that
    /// share as long, as a dropped ball does; 0 before it starts and after <paramref name="duration"/>.</summary>
    public static double Bounce(double t, double duration, int arcs)
    {
        if (!(t > 0) || !(duration > 0) || t >= duration || arcs <= 0)
        {
            return 0;
        }
        var total = 0.0;
        for (var k = 0; k < arcs; k++)
        {
            total += Math.Sqrt(Math.Pow(FlashTokens.Dock.BounceRestitution, k));
        }
        var at = t / duration * total;
        for (var k = 0; k < arcs; k++)
        {
            var height = Math.Pow(FlashTokens.Dock.BounceRestitution, k);
            var span = Math.Sqrt(height);
            if (at < span)
            {
                var f = at / span;
                return height * 4 * f * (1 - f);
            }
            at -= span;
        }
        return 0;
    }
}

/// <summary>
/// The live values of one dock between frames: each icon's scale and bounce, the name pill's opacity and the
/// auto-hide slide. Targets are set as the pointer moves; <see cref="Step"/> advances everything to a time and says
/// whether anything still moves, so the frame clock runs only while it does and the dock costs nothing at rest.
/// </summary>
public sealed class DockAnimator
{
    private double[] _scale = [];
    private double[] _target = [];
    private double[] _bounceStart = [];
    private bool[] _launch = [];
    private double _now;
    private bool _started;

    /// <summary>The name pill's opacity, 0 to 1.</summary>
    public double Tooltip { get; private set; }

    /// <summary>The name pill's target opacity.</summary>
    public double TooltipTarget { get; set; }

    /// <summary>The auto-hide slide: 0 shown, 1 fully hidden.</summary>
    public double Hide { get; private set; }

    /// <summary>The slide's target.</summary>
    public double HideTarget { get; set; }

    /// <summary>How many icons the animator holds.</summary>
    public int Count => _scale.Length;

    /// <summary>Sets the number of icons; existing ones keep their values, new ones start at rest.</summary>
    public void Resize(int count)
    {
        count = Math.Max(0, count);
        if (count == _scale.Length)
        {
            return;
        }
        var keep = Math.Min(count, _scale.Length);
        var scale = new double[count];
        var target = new double[count];
        var start = new double[count];
        var launch = new bool[count];
        Array.Fill(scale, 1.0);
        Array.Fill(target, 1.0);
        Array.Fill(start, double.NaN);
        Array.Copy(_scale, scale, keep);
        Array.Copy(_target, target, keep);
        Array.Copy(_bounceStart, start, keep);
        Array.Copy(_launch, launch, keep);
        (_scale, _target, _bounceStart, _launch) = (scale, target, start, launch);
    }

    /// <summary>Sets every icon's target scale (missing ones rest at 1).</summary>
    public void SetScaleTargets(IReadOnlyList<double> targets)
    {
        ArgumentNullException.ThrowIfNull(targets);
        for (var i = 0; i < _target.Length; i++)
        {
            _target[i] = i < targets.Count && double.IsFinite(targets[i]) ? targets[i] : 1.0;
        }
    }

    /// <summary>Jumps every value to its target at once (a new layout, or motion turned off).</summary>
    public void Snap()
    {
        Array.Copy(_target, _scale, _target.Length);
        Array.Fill(_bounceStart, double.NaN);
        Tooltip = TooltipTarget;
        Hide = HideTarget;
    }

    /// <summary>Starts a bounce on icon <paramref name="index"/> at <paramref name="now"/> seconds: the tall launch
    /// bounce of an app that is starting, or the small hop of one already running.</summary>
    public void Bounce(int index, bool launch, double now)
    {
        if (index >= 0 && index < _bounceStart.Length)
        {
            _bounceStart[index] = now;
            _launch[index] = launch;
        }
    }

    /// <summary>Icon <paramref name="index"/>'s scale now.</summary>
    public double Scale(int index) => index >= 0 && index < _scale.Length ? _scale[index] : 1.0;

    /// <summary>How far icon <paramref name="index"/> is lifted at <paramref name="now"/>, in the unit of
    /// <paramref name="launchHeight"/> and <paramref name="hopHeight"/>.</summary>
    public double Lift(int index, double now, double launchHeight, double hopHeight)
    {
        if (index < 0 || index >= _bounceStart.Length || double.IsNaN(_bounceStart[index]))
        {
            return 0;
        }
        var t = now - _bounceStart[index];
        return _launch[index]
            ? launchHeight * DockMotion.Bounce(t, FlashTokens.Dock.BounceDuration, (int)FlashTokens.Dock.BounceCount)
            : hopHeight * DockMotion.Bounce(t, FlashTokens.Dock.HopDuration, 1);
    }

    /// <summary>Advances every value to <paramref name="now"/> seconds; true while anything still moves.</summary>
    public bool Step(double now)
    {
        var dt = _started ? Math.Clamp(now - _now, 0, MaxStep) : 0;
        _started = true;
        _now = now;
        var moving = false;
        for (var i = 0; i < _scale.Length; i++)
        {
            _scale[i] = DockMotion.Approach(_scale[i], _target[i], dt, FlashTokens.Dock.MotionHalfLife);
            moving |= _scale[i] != _target[i];
            if (!double.IsNaN(_bounceStart[i]))
            {
                var duration = _launch[i] ? FlashTokens.Dock.BounceDuration : FlashTokens.Dock.HopDuration;
                if (now - _bounceStart[i] >= duration)
                {
                    _bounceStart[i] = double.NaN;
                }
                else
                {
                    moving = true;
                }
            }
        }
        Tooltip = DockMotion.Approach(Tooltip, TooltipTarget, dt, FlashTokens.Dock.FadeHalfLife);
        Hide = DockMotion.Approach(Hide, HideTarget, dt, FlashTokens.Dock.SlideHalfLife);
        return moving || Tooltip != TooltipTarget || Hide != HideTarget;
    }

    /// <summary>Forgets the last step's time, so the first step after a pause does not jump by the pause.</summary>
    public void Pause() => _started = false;

    // A stalled frame (a breakpoint, a busy thread) moves as one frame of a slow clock, never a teleport.
    private const double MaxStep = 0.05;
}
