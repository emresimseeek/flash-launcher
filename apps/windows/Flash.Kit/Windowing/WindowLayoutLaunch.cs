using Flash.Core;
using Flash.Kit.Apps;
using Placement = Flash.Core.WindowPlacement;

namespace Flash.Kit.Windowing;

/// <summary>Starts the apps a saved layout names that are not running (the catalog and app opener in the app, a fake in the tests).</summary>
public interface ILayoutAppLauncher
{
    /// <summary>Starts <paramref name="appId"/> (an AUMID or a lower-case exe name, as the layout saved it);
    /// false when it is not an installed app or its launch failed at once.</summary>
    Task<bool> LaunchAsync(string appId, CancellationToken cancel);
}

/// <summary>How long a restore waits for apps it started.</summary>
/// <param name="Timeout">The one deadline every started app shares for its first window to appear.</param>
/// <param name="PollInterval">How often the windows are listed again while waiting.</param>
/// <param name="Settle">The pause after the last window appeared, so a fresh window finishes its own first
/// placement before it is moved.</param>
public sealed record LayoutLaunchOptions(TimeSpan Timeout, TimeSpan PollInterval, TimeSpan Settle)
{
    /// <summary>Eight seconds in steps of a quarter second, then a short settle.</summary>
    public static LayoutLaunchOptions Default { get; } = new(TimeSpan.FromSeconds(8), TimeSpan.FromMilliseconds(250), TimeSpan.FromMilliseconds(400));
}

/// <summary>
/// A saved-layout restore that first starts the apps the layout names but that are not running, waits (off the
/// UI thread, against one shared deadline) for each one's first window, and then places every window as
/// <see cref="WindowLayoutRestore.Apply"/> does. An app that does not start, or whose window does not appear
/// in time, is skipped; the status line stays "Placed X of Y windows".
/// </summary>
public static class WindowLayoutLaunch
{
    /// <summary>The distinct apps the layout names that have no window open now, in layout order.</summary>
    public static IReadOnlyList<string> MissingApps(WindowLayout layout, IReadOnlyList<LayoutWindow> windows, string? ownAppId)
    {
        ArgumentNullException.ThrowIfNull(layout);
        ArgumentNullException.ThrowIfNull(windows);
        var running = new HashSet<string>(windows.Select(w => w.AppId), StringComparer.OrdinalIgnoreCase);
        var missing = new List<string>();
        foreach (var entry in layout.Entries)
        {
            if (entry.App.Length == 0 || running.Contains(entry.App)
                || (ownAppId is not null && string.Equals(entry.App, ownAppId, StringComparison.OrdinalIgnoreCase))
                || missing.Contains(entry.App, StringComparer.OrdinalIgnoreCase))
            {
                continue;
            }
            missing.Add(entry.App);
        }
        return missing;
    }

    /// <summary>
    /// The catalog id that opens <paramref name="appId"/>: the entry with that id, else a packaged AUMID as it
    /// is, else the classic shortcut whose target is that exe; null when nothing installed matches.
    /// </summary>
    public static string? ResolveLaunchId(string appId, IEnumerable<AppEntry> catalog)
    {
        ArgumentNullException.ThrowIfNull(catalog);
        if (string.IsNullOrWhiteSpace(appId))
        {
            return null;
        }
        AppEntry? byTarget = null;
        foreach (var entry in catalog)
        {
            if (string.Equals(entry.Id, appId, StringComparison.OrdinalIgnoreCase))
            {
                return entry.Id;
            }
            if (byTarget is null && entry.TargetPath is { Length: > 0 } target
                && string.Equals(Path.GetFileName(target), appId, StringComparison.OrdinalIgnoreCase))
            {
                byTarget = entry;
            }
        }
        if (appId.Contains('!', StringComparison.Ordinal))
        {
            return appId;
        }
        return byTarget?.Id;
    }

    /// <summary>
    /// Starts the missing apps, waits for their windows and restores <paramref name="layout"/>.
    /// <paramref name="delay"/> waits between window listings (Task.Delay in the app). Cancelling stops the wait;
    /// nothing is placed then.
    /// </summary>
    public static async Task<LayoutRestoreResult> ApplyAsync(
        WindowLayout layout,
        ILayoutWindowDriver driver,
        Func<WindowRequest, Placement> place,
        string? ownAppId,
        ILayoutAppLauncher launcher,
        LayoutLaunchOptions options,
        Func<TimeSpan, CancellationToken, Task> delay,
        CancellationToken cancel)
    {
        ArgumentNullException.ThrowIfNull(layout);
        ArgumentNullException.ThrowIfNull(driver);
        ArgumentNullException.ThrowIfNull(launcher);
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(delay);
        var missing = layout.Entries.Count == 0 ? [] : MissingApps(layout, driver.Windows(), ownAppId);
        var waiting = new List<string>();
        var notStarted = 0;
        foreach (var app in missing)
        {
            cancel.ThrowIfCancellationRequested();
            bool started;
            try
            {
                started = await launcher.LaunchAsync(app, cancel).ConfigureAwait(false);
            }
            catch (Exception e) when (e is InvalidOperationException or TimeoutException)
            {
                started = false;
            }
            if (started)
            {
                waiting.Add(app);
            }
            else
            {
                notStarted++;
            }
        }
        var launched = waiting.Count;
        if (launched > 0)
        {
            var waited = await WaitForWindowsAsync(driver, waiting, options, delay, cancel).ConfigureAwait(false);
            if (waited && options.Settle > TimeSpan.Zero)
            {
                await delay(options.Settle, cancel).ConfigureAwait(false);
            }
        }
        cancel.ThrowIfCancellationRequested();
        var result = WindowLayoutRestore.Apply(layout, driver, place, ownAppId);
        return result with { Launched = launched, NotStarted = notStarted, TimedOut = waiting.Count };
    }

    // Removes each app from the list once a window of it shows; true when every one showed before the deadline.
    private static async Task<bool> WaitForWindowsAsync(ILayoutWindowDriver driver, List<string> waiting, LayoutLaunchOptions options,
        Func<TimeSpan, CancellationToken, Task> delay, CancellationToken cancel)
    {
        var step = options.PollInterval > TimeSpan.Zero ? options.PollInterval : TimeSpan.FromMilliseconds(100);
        var elapsed = TimeSpan.Zero;
        while (true)
        {
            var open = new HashSet<string>(driver.Windows().Select(w => w.AppId), StringComparer.OrdinalIgnoreCase);
            _ = waiting.RemoveAll(open.Contains);
            if (waiting.Count == 0)
            {
                return true;
            }
            if (elapsed >= options.Timeout)
            {
                return false;
            }
            await delay(step, cancel).ConfigureAwait(false);
            elapsed += step;
        }
    }
}
