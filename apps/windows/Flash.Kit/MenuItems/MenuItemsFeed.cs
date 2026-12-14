using System.Globalization;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.MenuItems;

/// <summary>Reads the menus of a window; the app's reader asks the system (menu handles, UI Automation).</summary>
public interface IMenuReader
{
    /// <summary>The window's top-level menus, or an empty list when it has none this reader understands (games,
    /// apps drawn without menus). Called off the UI thread.</summary>
    IReadOnlyList<IMenuNode> ReadRoots(nint window, CancellationToken ct);
}

/// <summary>Runs a menu item in its window.</summary>
public interface IMenuInvoker
{
    /// <summary>Brings <paramref name="window"/> back to the front; false when Windows refused.</summary>
    bool Focus(nint window);

    /// <summary>Runs <paramref name="entry"/> in <paramref name="window"/>; false when the item could not be run.</summary>
    bool Invoke(nint window, MenuEntry entry);
}

/// <summary>
/// The Search Menu Items feed. Entering the scope reads the menus of the window that was in front before the
/// launcher, off the UI thread and within <see cref="MenuWalkBudget"/>; the result goes to the core only if the
/// scope is still open and no newer read started. Leaving the scope or hiding sends the core an empty list and
/// forgets every title. Running an item gives the focus back to its window first, then runs it off the UI thread.
/// Titles are never logged.
/// </summary>
public sealed class MenuItemsFeed(
    IMenuReader reader,
    IMenuInvoker invoker,
    Action<string, IReadOnlyList<MenuItemRecord>> push,
    Action<Action> toUi,
    Action<string?> status,
    MenuWalkBudget? budget = null,
    Func<Action, Task>? offUi = null,
    Func<long>? clockMs = null)
{
    /// <summary>How long the items of a scope that just closed can still be run: running an item hides the
    /// launcher, which closes the scope, before the press arrives.</summary>
    public const long PressGraceMs = 3000;

    /// <summary>Shown when the app in front has no menus Flash can read.</summary>
    public const string NoMenusText = "This app has no menu bar Flash can read";

    /// <summary>Shown when no window was in front.</summary>
    public const string NoWindowText = "Search Menu Items needs an app window in front";

    /// <summary>Shown when the picked item is gone (the scope was left or the menus were read again).</summary>
    public const string GoneText = "That menu item is no longer available";

    /// <summary>Shown when the app did not run the item.</summary>
    public const string FailedText = "The app did not run that menu item";

    private readonly MenuWalkBudget _budget = budget ?? MenuWalkBudget.Default;
    private readonly Func<Action, Task> _offUi = offUi ?? (work => Task.Run(work));
    private IReadOnlyDictionary<string, MenuEntry> _entries = new Dictionary<string, MenuEntry>();
    private CancellationTokenSource? _cts;
    private readonly Func<long> _clock = clockMs ?? (() => Environment.TickCount64);
    private IReadOnlyDictionary<string, MenuEntry> _retired = new Dictionary<string, MenuEntry>();
    private nint _retiredWindow;
    private long _retiredAt;
    private nint _window;
    private int _generation;

    /// <summary>Whether the scope is open (a read is running or its items are in the core).</summary>
    public bool IsActive { get; private set; }

    /// <summary>How many items can be run now.</summary>
    public int CommandCount => _entries.Count;

    /// <summary>Starts reading <paramref name="window"/>'s menus for the scope. Returns the task of the read (tests
    /// wait on it; the app does not).</summary>
    public Task Begin(nint window, string iconKey)
    {
        ForgetRetired();
        Stop();
        IsActive = true;
        _window = window;
        if (window == 0)
        {
            push(iconKey, []);
            status(NoWindowText);
            return Task.CompletedTask;
        }
        var generation = ++_generation;
        var cts = new CancellationTokenSource();
        _cts = cts;
        var ct = cts.Token;
        return _offUi(() =>
        {
            MenuWalkResult result;
            try
            {
                var roots = reader.ReadRoots(window, ct);
                result = MenuItemsWalker.Walk(roots, _budget, ct);
            }
            catch (Exception e) when (e is not OutOfMemoryException)
            {
                AppLog.Warn($"menu items read failed type={e.GetType().Name}");
                result = MenuWalkResult.Empty;
            }
            toUi(() => Deliver(generation, iconKey, result));
        });
    }

    /// <summary>Leaves the scope: a running read is dropped and the core's list is emptied.</summary>
    public void End()
    {
        if (!IsActive)
        {
            return;
        }
        _retired = _entries;
        _retiredWindow = _window;
        _retiredAt = _clock();
        Stop();
        IsActive = false;
        push("", []);
    }

    /// <summary>Runs the item <paramref name="token"/> names; <paramref name="done"/> gets null or the failure line on
    /// the UI thread.</summary>
    public Task Press(string token, Action<string?> done)
    {
        ArgumentNullException.ThrowIfNull(done);
        var (entry, window) = Find(token);
        ForgetRetired();
        if (entry is null || window == 0)
        {
            done(GoneText);
            return Task.CompletedTask;
        }
        return _offUi(() =>
        {
            string? line;
            try
            {
                // The item runs in its own window: menus act on the focused document, and Windows ignores a
                // WM_COMMAND or Invoke for a window that is not active in some apps.
                _ = invoker.Focus(window);
                line = invoker.Invoke(window, entry) ? null : FailedText;
            }
            catch (Exception e) when (e is not OutOfMemoryException)
            {
                AppLog.Warn($"menu item run failed type={e.GetType().Name}");
                line = FailedText;
            }
            toUi(() => done(line));
        });
    }

    private void Deliver(int generation, string iconKey, MenuWalkResult result)
    {
        if (!IsActive || generation != _generation)
        {
            return;
        }
        _entries = result.Entries;
        push(iconKey, result.Records);
        AppLog.Info(string.Create(CultureInfo.InvariantCulture,
            $"menu items read records={result.Records.Count} commands={result.CommandCount} skipped={result.Skipped} timed_out={result.TimedOut}"));
        status(result.CommandCount == 0 ? NoMenusText : null);
    }

    private (MenuEntry? Entry, nint Window) Find(string token)
    {
        if (IsActive && _entries.TryGetValue(token, out var live))
        {
            return (live, _window);
        }
        if (_clock() - _retiredAt <= PressGraceMs && _retired.TryGetValue(token, out var recent))
        {
            return (recent, _retiredWindow);
        }
        return (null, 0);
    }

    private void ForgetRetired()
    {
        _retired = new Dictionary<string, MenuEntry>();
        _retiredWindow = 0;
    }

    private void Stop()
    {
        _generation++;
        _cts?.Cancel();
        _cts?.Dispose();
        _cts = null;
        _entries = new Dictionary<string, MenuEntry>();
    }
}
