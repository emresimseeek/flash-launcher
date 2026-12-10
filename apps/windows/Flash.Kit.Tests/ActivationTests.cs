using System.Diagnostics;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class ActivationTests
{
    [Fact]
    public void ActivationArgumentsAreReadOnce()
    {
        var reads = 0;
        var context = new LaunchContext<string>(() =>
        {
            reads++;
            return "--timing-file t.log";
        }, a => a);
        Assert.Equal("--timing-file t.log", context.Arguments);
        Assert.Equal("--timing-file t.log", context.Activation);
        Assert.Equal("--timing-file t.log", context.Arguments);
        Assert.Equal(1, reads);
    }

    [Fact]
    public void OtherActivationKindsHaveNoArguments()
    {
        var context = new LaunchContext<object>(() => new object(), _ => null);
        Assert.Equal("", context.Arguments);
    }

    [Fact]
    public void RedirectWaitIsBounded()
    {
        var bound = TimeSpan.FromMilliseconds(200);
        var watch = Stopwatch.StartNew();
        var finished = RedirectWait.Run(() => new TaskCompletionSource().Task, bound, (h, t) => h.WaitOne(t));
        Assert.False(finished);
        Assert.True(watch.Elapsed < bound + TimeSpan.FromSeconds(2), $"waited {watch.ElapsedMilliseconds} ms");
    }

    [Fact]
    public void AHungRedirectNeverLooksFinishedToALateWait()
    {
        // The caller's wait may wake well after the bound (a busy or descheduled thread); the redirect
        // has still not ended, so the answer is still a timeout.
        var bound = TimeSpan.FromMilliseconds(50);
        Assert.False(RedirectWait.Run(() => new TaskCompletionSource().Task, bound, (h, t) => h.WaitOne(t * 10)));
    }

    [Fact]
    public void FinishedRedirectEndsTheWait()
    {
        Assert.True(RedirectWait.Run(() => Task.CompletedTask, TimeSpan.FromSeconds(5), (h, t) => h.WaitOne(t)));
        Assert.True(RedirectWait.Run(() => Task.FromException(new InvalidOperationException()), TimeSpan.FromSeconds(5), (h, t) => h.WaitOne(t)));
        Assert.True(RedirectWait.Run(() => Task.FromCanceled(new CancellationToken(true)), TimeSpan.FromSeconds(5), (h, t) => h.WaitOne(t)));
        Assert.True(RedirectWait.Run(() => throw new InvalidOperationException(), TimeSpan.FromSeconds(5), (h, t) => h.WaitOne(t)));
    }

    [Fact]
    public void RedirectBeforeTheQueueIsReplayedOnce()
    {
        var gate = new ActivationGate();
        var replays = 0;
        Assert.True(gate.Arrive());
        Assert.True(gate.Arrive());
        gate.Open(work =>
        {
            work();
            return true;
        }, () => replays++);
        Assert.Equal(1, replays);
        Assert.True(gate.Arrive());
        Assert.Equal(2, replays);
    }

    [Fact]
    public async Task RedirectRacingTheStartIsNeverLost()
    {
        var token = TestContext.Current.CancellationToken;
        for (var run = 0; run < 200; run++)
        {
            var gate = new ActivationGate();
            var replays = 0;
            using var start = new Barrier(2);
            var arrival = Task.Run(() =>
            {
                start.SignalAndWait(token);
                _ = gate.Arrive();
            }, token);
            start.SignalAndWait(token);
            gate.Open(work =>
            {
                work();
                return true;
            }, () => Interlocked.Increment(ref replays));
            await arrival;
            Assert.Equal(1, replays);
        }
    }

    [Fact]
    public void RefusedRedirectIsReported()
    {
        var gate = new ActivationGate();
        gate.Open(_ => false, () => { });
        Assert.False(gate.Arrive());
    }
}
