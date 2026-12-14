namespace Flash.Kit.Welcome;

/// <summary>One confetti piece: where it is, how it moves and turns, and which of the palette's colours it wears.</summary>
public record struct ConfettiPiece(double X, double Y, double VelocityX, double VelocityY, double Angle, double Spin, int Colour);

/// <summary>
/// The welcome window's last-page confetti, as plain numbers the view draws: two bursts thrown up and inward
/// from the lower corners, falling under gravity until the time is up. The view owns the clock; a seed makes a
/// run repeatable for the tests.
/// </summary>
public sealed class ConfettiField
{
    private readonly ConfettiPiece[] _pieces;
    private readonly double _gravity;
    private readonly double _duration;
    private double _elapsed;

    /// <param name="width">The field's width; the bursts start at its lower corners.</param>
    /// <param name="height">The field's height.</param>
    /// <param name="count">Pieces in both bursts together.</param>
    /// <param name="colours">Colours in the palette; each piece takes one by index.</param>
    /// <param name="speed">Launch speed, per second.</param>
    /// <param name="gravity">Downward pull, per second squared.</param>
    /// <param name="duration">Seconds until the field is done.</param>
    /// <param name="seed">The random seed.</param>
    public ConfettiField(double width, double height, int count, int colours, double speed, double gravity, double duration, int seed)
    {
        _gravity = gravity;
        _duration = duration;
        var random = new Random(seed);
        _pieces = new ConfettiPiece[Math.Max(0, count)];
        for (var i = 0; i < _pieces.Length; i++)
        {
            var fromLeft = i % 2 == 0;
            // Up and inward, spread across a quarter turn so the bursts cross over the middle.
            var angle = (fromLeft ? -Math.PI / 3 : -2 * Math.PI / 3) + ((random.NextDouble() - 0.5) * Math.PI / 4);
            var launch = speed * (0.6 + (random.NextDouble() * 0.6));
            _pieces[i] = new ConfettiPiece(
                fromLeft ? 0 : width,
                height,
                Math.Cos(angle) * launch,
                Math.Sin(angle) * launch,
                random.NextDouble() * 360,
                (random.NextDouble() - 0.5) * 720,
                colours > 0 ? i % colours : 0);
        }
    }

    /// <summary>The pieces now.</summary>
    public IReadOnlyList<ConfettiPiece> Pieces => _pieces;

    /// <summary>Whether the time is up; the view then clears the field.</summary>
    public bool IsDone => _elapsed >= _duration;

    /// <summary>How far through its time the field is, from 0 to 1; the view fades the pieces with it.</summary>
    public double Progress => _duration <= 0 ? 1 : Math.Min(1, _elapsed / _duration);

    /// <summary>Moves every piece on by <paramref name="seconds"/>.</summary>
    public void Advance(double seconds)
    {
        if (seconds <= 0 || IsDone)
        {
            return;
        }
        _elapsed += seconds;
        for (var i = 0; i < _pieces.Length; i++)
        {
            var p = _pieces[i];
            var vy = p.VelocityY + (_gravity * seconds);
            _pieces[i] = p with
            {
                X = p.X + (p.VelocityX * seconds),
                Y = p.Y + (vy * seconds),
                VelocityY = vy,
                Angle = (p.Angle + (p.Spin * seconds)) % 360,
            };
        }
    }
}
