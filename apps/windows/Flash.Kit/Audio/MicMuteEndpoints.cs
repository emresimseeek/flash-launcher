namespace Flash.Kit.Audio;

/// <summary>
/// One active capture endpoint as last read. An endpoint whose mute state could not be read is reported
/// as live, so the muted light is never shown for a microphone that may be recording.
/// </summary>
public readonly record struct MicEndpoint(string Id, bool IsMuted);

/// <summary>
/// Every active capture endpoint at read time. The default device is not part of it: every active endpoint
/// is muted, so switching the default cannot change what the LED should say.
/// </summary>
public sealed record MicMuteSnapshot(IReadOnlyList<MicEndpoint> Endpoints)
{
    /// <summary>True when at least one microphone exists and every one of them reads muted.</summary>
    public bool AllMuted => Endpoints.Count > 0 && Endpoints.All(e => e.IsMuted);

    /// <summary>Number of endpoints that are not muted.</summary>
    public int LiveCount => Endpoints.Count(e => !e.IsMuted);
}

/// <summary>What one endpoint's mute call did.</summary>
public enum MicSetOutcome
{
    /// <summary>The call succeeded and changed the endpoint's state.</summary>
    Changed,

    /// <summary>The call succeeded but the endpoint was already in the requested state.</summary>
    Unchanged,

    /// <summary>The endpoint could not be opened or the call failed.</summary>
    Failed,
}

/// <summary>Platform seam over the system's capture endpoints. Called off the UI thread.</summary>
public interface IMicMuteDriver
{
    /// <summary>Reads every active capture endpoint, or null when the endpoint list itself cannot be read.</summary>
    MicMuteSnapshot? Read();

    /// <summary>
    /// Sets the mute state of each listed endpoint that is still active. Ids that are no longer active are
    /// left out of the result.
    /// </summary>
    IReadOnlyDictionary<string, MicSetOutcome> SetMuted(IReadOnlyCollection<string> ids, bool muted);
}

/// <summary>What a worker pass did.</summary>
public enum MicMuteOp
{
    /// <summary>A background re-read while the muted light is shown.</summary>
    Poll,

    /// <summary>A user toggle that muted live endpoints.</summary>
    Mute,

    /// <summary>A user toggle that unmuted endpoints.</summary>
    Unmute,

    /// <summary>A user toggle that found nothing to act on (no microphone or an unreadable list).</summary>
    None,
}

/// <summary>Immutable result of a worker pass, applied to <see cref="MicMuteModel"/> on the UI thread.</summary>
/// <param name="Snapshot">The read taken after any mute calls, or null when it could not be read.</param>
/// <param name="Owned">Endpoints Flash muted and has not yet restored.</param>
/// <param name="Op">What the pass did.</param>
/// <param name="Failed">Endpoints whose mute call failed and were left as they were.</param>
public sealed record MicMuteResult(MicMuteSnapshot? Snapshot, IReadOnlySet<string> Owned, MicMuteOp Op, int Failed);

/// <summary>
/// The worker side of Mic Mute: every decision about which endpoints to touch, made from a fresh read.
/// Runs off the UI thread with an immutable copy of the endpoints Flash owns.
/// </summary>
public static class MicMuteOps
{
    /// <summary>
    /// Mutes every live endpoint when any is live; otherwise unmutes the endpoints Flash muted, or every
    /// endpoint when Flash muted none of them (the user asked to unmute and nothing else would change).
    /// </summary>
    public static MicMuteResult Toggle(IMicMuteDriver driver, IReadOnlySet<string> owned)
    {
        ArgumentNullException.ThrowIfNull(driver);
        ArgumentNullException.ThrowIfNull(owned);
        var before = driver.Read();
        if (before is null || before.Endpoints.Count == 0)
        {
            return new MicMuteResult(before, Prune(owned, before), MicMuteOp.None, 0);
        }
        return before.AllMuted ? Unmute(driver, before, owned) : Mute(driver, before, owned);
    }

    /// <summary>Re-reads the endpoints and drops the ones that were unmuted outside Flash.</summary>
    public static MicMuteResult Poll(IMicMuteDriver driver, IReadOnlySet<string> owned)
    {
        ArgumentNullException.ThrowIfNull(driver);
        ArgumentNullException.ThrowIfNull(owned);
        var snapshot = driver.Read();
        return new MicMuteResult(snapshot, Prune(owned, snapshot), MicMuteOp.Poll, 0);
    }

    /// <summary>A pass that could not run at all: the state is unknown, so nothing is claimed muted.</summary>
    public static MicMuteResult Unknown(IReadOnlySet<string> owned, MicMuteOp op) =>
        new(null, owned, op, 0);

    /// <summary>The endpoints <paramref name="owned"/> still holds after a read. Absent ones stay, so a
    /// microphone Flash muted and that was unplugged is still restored when it comes back.</summary>
    public static IReadOnlySet<string> Prune(IReadOnlySet<string> owned, MicMuteSnapshot? snapshot)
    {
        ArgumentNullException.ThrowIfNull(owned);
        if (snapshot is null)
        {
            return owned;
        }
        var live = snapshot.Endpoints.Where(e => !e.IsMuted).Select(e => e.Id).ToHashSet(StringComparer.Ordinal);
        return owned.Where(id => !live.Contains(id)).ToHashSet(StringComparer.Ordinal);
    }

    /// <summary>The endpoints an unmute restores.</summary>
    public static IReadOnlyList<string> RestoreTargets(MicMuteSnapshot snapshot, IReadOnlySet<string> owned)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        ArgumentNullException.ThrowIfNull(owned);
        var muted = snapshot.Endpoints.Where(e => e.IsMuted).Select(e => e.Id).ToList();
        var mine = muted.Where(owned.Contains).ToList();
        return mine.Count > 0 ? mine : muted;
    }

    // A partial mute is rolled back: leaving some microphones muted while the light says live would
    // strand them, since the next toggle would try to mute again rather than restore them.
    private static MicMuteResult Mute(IMicMuteDriver driver, MicMuteSnapshot before, IReadOnlySet<string> owned)
    {
        var targets = before.Endpoints.Where(e => !e.IsMuted).Select(e => e.Id).ToList();
        var outcomes = driver.SetMuted(targets, muted: true);
        var failed = outcomes.Count(o => o.Value == MicSetOutcome.Failed);
        var changed = outcomes.Where(o => o.Value == MicSetOutcome.Changed).Select(o => o.Key).ToList();
        var next = owned.ToHashSet(StringComparer.Ordinal);
        if (failed > 0 && changed.Count > 0)
        {
            var undone = driver.SetMuted(changed, muted: false);
            changed = changed.Where(id => !undone.TryGetValue(id, out var o) || o == MicSetOutcome.Failed).ToList();
        }
        next.UnionWith(changed);
        var after = driver.Read();
        return new MicMuteResult(after, Prune(next, after), MicMuteOp.Mute, failed);
    }

    private static MicMuteResult Unmute(IMicMuteDriver driver, MicMuteSnapshot before, IReadOnlySet<string> owned)
    {
        var targets = RestoreTargets(before, owned);
        var outcomes = driver.SetMuted(targets, muted: false);
        var failed = outcomes.Count(o => o.Value == MicSetOutcome.Failed);
        var next = owned.ToHashSet(StringComparer.Ordinal);
        next.ExceptWith(outcomes.Where(o => o.Value != MicSetOutcome.Failed).Select(o => o.Key));
        var after = driver.Read();
        return new MicMuteResult(after, Prune(next, after), MicMuteOp.Unmute, failed);
    }
}
