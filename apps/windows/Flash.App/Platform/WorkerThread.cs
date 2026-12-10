using System.Collections.Concurrent;
using Flash.Kit.Support;

namespace Flash.App.Platform;

/// <summary>A thread that runs queued work in order: the capture worker and the password-field thread.
/// Each has one owner of its state, so nothing it holds is touched from two threads.</summary>
internal sealed partial class WorkerThread : IDisposable
{
    private readonly BlockingCollection<Action> _work = [];
    private readonly Thread _thread;

    /// <param name="name">The thread's name.</param>
    /// <param name="start">Runs first on the thread (an apartment, a COM object).</param>
    /// <param name="end">Runs last on the thread.</param>
    public WorkerThread(string name, Action? start = null, Action? end = null)
    {
        _thread = new Thread(() =>
        {
            try
            {
                start?.Invoke();
                foreach (var work in _work.GetConsumingEnumerable())
                {
                    try
                    {
                        work();
                    }
                    catch (Exception e)
                    {
                        AppLog.Error($"{name} work failed: {e.GetType().Name}");
                    }
                }
            }
            finally
            {
                end?.Invoke();
            }
        })
        { IsBackground = true, Name = name };
        _thread.Start();
    }

    /// <summary>Queues work; false once the worker is stopping.</summary>
    public bool Post(Action work)
    {
        try
        {
            return _work.TryAdd(work);
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }

    /// <summary>Runs what is queued, then ends the thread (bounded).</summary>
    public void Dispose()
    {
        _work.CompleteAdding();
        if (!_thread.Join(TimeSpan.FromSeconds(1)))
        {
            // Still running: the queue stays for it.
            AppLog.Warn($"{_thread.Name} did not end in time");
            return;
        }
        _work.Dispose();
    }
}
