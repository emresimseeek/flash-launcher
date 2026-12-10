namespace Flash.Kit.Launcher;

/// <summary>
/// Builds the home before the next show, so the show itself only uncloaks (UI thread). Requests in one
/// UI-thread turn coalesce into one call, and the state is checked again when it runs: a home is built
/// only while the panel is hidden, or shown with an empty query in the root scope, in expanded mode.
/// </summary>
public sealed class HomePrefetch(Action<Action> post, Func<bool> canRun, Action run)
{
    /// <summary>When false the show builds the home itself (the fallback if prefetching costs the show).</summary>
    public static readonly bool Enabled = true;

    private bool _pending;

    /// <summary>Whether a run is queued.</summary>
    public bool Pending => _pending;

    /// <summary>Asks for one home build in a later turn of the UI thread.</summary>
    public void Request()
    {
        if (_pending)
        {
            return;
        }
        _pending = true;
        post(() =>
        {
            _pending = false;
            if (canRun())
            {
                run();
            }
        });
    }
}
