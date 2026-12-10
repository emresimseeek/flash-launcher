using Flash.Kit.Apps;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.Kit.Keys;

/// <summary>What the expansion job checks about the front before it touches anything.</summary>
public interface IExpansionChecks
{
    /// <summary>The foreground window now.</summary>
    nint ForegroundWindow();

    /// <summary>Whether a window is one of Flash's.</summary>
    bool IsFlashWindow(nint window);

    /// <summary>The integrity of the app in front.</summary>
    TargetIntegrity Integrity();
}

/// <summary>
/// Runs expansions one at a time on the clipboard thread. Before anything is touched the job drops itself
/// when Flash quits, when the front changed since the keyword or a key or click cancelled it, when the
/// target runs elevated, or when the focused field may be a password field (no answer in time counts as
/// one). Then the paste service saves, erases, pastes and restores; the generation moves after it.
/// </summary>
public sealed class ExpansionPerformer(
    PasteService paste,
    KeyLane lane,
    IExpansionChecks checks,
    IPasswordFieldProbe password,
    IUiTimers timers,
    Action<string?> status,
    Action<string> timingLine)
{
    /// <summary>How long the password question may take.</summary>
    public static readonly TimeSpan PasswordLimit = TimeSpan.FromMilliseconds(150);

    /// <summary>"Flash can't expand snippets in apps running as administrator".</summary>
    public const string ElevatedText = "Flash can't expand snippets in apps running as administrator";

    private readonly Queue<ExpansionRequest> _queue = new();
    private bool _running;

    /// <summary>How many expansions were dropped for a password field (or no answer).</summary>
    public int PasswordDrops { get; private set; }

    /// <summary>How many were cancelled.</summary>
    public int Cancelled { get; private set; }

    /// <summary>Queues an expansion (clipboard thread); a second one waits for the first.</summary>
    public void Enqueue(ExpansionRequest request)
    {
        _queue.Enqueue(request);
        if (!_running)
        {
            Next();
        }
    }

    private void Next()
    {
        if (!_queue.TryDequeue(out var request))
        {
            _running = false;
            return;
        }
        _running = true;
        Run(request, Next);
    }

    private void Run(ExpansionRequest request, Action next)
    {
        var job = TimingProbe.Now();
        var dropped = lane.Dropped;
        void Finish(string dropReason, ExpandResult result)
        {
            if (lane.Pending == request.Ticket)
            {
                lane.Pending = null;
            }
            var cancelled = dropReason == "cancelled" || result.Outcome == ExpandOutcome.Cancelled;
            if (cancelled)
            {
                Cancelled++;
                lane.BumpGeneration();
            }
            if (result.Outcome is ExpandOutcome.Done or ExpandOutcome.KeysBlocked)
            {
                // Flash's own keys are still arriving at the key thread: count them once the window closed.
                _ = timers.Once(KeyLane.InjectionWindow + TimeSpan.FromMilliseconds(10), () => Line(request, job, result, dropped, dropReason, cancelled));
            }
            else
            {
                Line(request, job, result, dropped, dropReason, cancelled);
            }
            if (result.Outcome == ExpandOutcome.KeysBlocked)
            {
                AppLog.Warn("expand keys not taken");
            }
            next();
        }
        if (lane.Quitting)
        {
            Finish("quitting", default);
            return;
        }
        if (!SameFront(request) || request.Ticket.IsCancelled)
        {
            Finish("cancelled", default);
            return;
        }
        if (checks.Integrity() != TargetIntegrity.Medium)
        {
            status(ElevatedText);
            Finish("elevated", default);
            return;
        }
        var answered = false;
        IDisposable? limit = null;
        void Answer(bool? isPassword)
        {
            if (answered)
            {
                return;
            }
            answered = true;
            limit?.Dispose();
            if (isPassword != false)
            {
                PasswordDrops++;
                Finish("password", default);
                return;
            }
            paste.Expand(request.Erase, request.Text, () => !lane.Quitting && SameFront(request) && request.Ticket.TryStartInjecting(), result =>
            {
                if (result.Line is { } line)
                {
                    status(line);
                }
                else if (result.Outcome == ExpandOutcome.Done)
                {
                    status(null);
                }
                Finish(result.Outcome == ExpandOutcome.CannotSave ? "busy" : "-", result);
            });
        }
        limit = timers.Once(PasswordLimit, () => Answer(null));
        password.Ask(Answer);
    }

    private bool SameFront(ExpansionRequest request)
    {
        var front = checks.ForegroundWindow();
        return front == request.Window && !checks.IsFlashWindow(front);
    }

    private void Line(ExpansionRequest request, long job, ExpandResult result, (int ByTag, int ByWindow) before, string dropReason, bool cancelled)
    {
        var after = lane.Dropped;
        var byTag = after.ByTag - before.ByTag;
        var byWindow = after.ByWindow - before.ByWindow;
        var by = byTag > 0 ? "tag" : byWindow > 0 ? "window" : "none";
        var scalars = request.Text.EnumerateRunes().Count();
        timingLine($"expand erase={request.Erase} scalars={scalars} t_key={request.KeyStamp} t_job={job} t_erase={result.EraseStamp} t_ctrlv={result.CtrlVStamp} own_dropped={byTag + byWindow} by={by} cancelled={(cancelled ? 1 : 0)} dropped={dropReason}");
    }
}
