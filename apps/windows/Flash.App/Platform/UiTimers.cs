using Flash.Kit.Apps;
using Microsoft.UI.Dispatching;

namespace Flash.App.Platform;

/// <summary>One-shot timers on the UI thread's dispatcher queue.</summary>
internal sealed partial class UiTimers(DispatcherQueue queue) : IUiTimers
{
    public IDisposable Once(TimeSpan delay, Action action)
    {
        var timer = queue.CreateTimer();
        timer.Interval = delay;
        timer.IsRepeating = false;
        timer.Tick += (t, _) =>
        {
            t.Stop();
            action();
        };
        timer.Start();
        return new Stopper(timer);
    }

    private sealed partial class Stopper(DispatcherQueueTimer timer) : IDisposable
    {
        public void Dispose() => timer.Stop();
    }
}
