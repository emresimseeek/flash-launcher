using Flash.Kit.Audio;

namespace Flash.Kit.Tests;

public sealed class MicMutePassGateTests
{
    private readonly FakeTimers _timers = new();
    private readonly List<bool> _started = [];
    private readonly MicMutePassGate _gate;

    public MicMutePassGateTests() => _gate = new MicMutePassGate(_timers, _started.Add);

    [Fact]
    public void Toggle_StartsOnePassAndQueuesOneMoreWhileBusy()
    {
        _gate.RequestToggle();
        _gate.RequestToggle();
        _gate.RequestToggle();

        Assert.Equal(new[] { true }, _started);
        Assert.True(_gate.IsBusy);

        var applied = 0;
        _gate.Finish(toggle: true, () => applied++);

        Assert.Equal(1, applied);
        Assert.Equal(new[] { true, true }, _started);
        Assert.True(_gate.IsBusy);
    }

    [Fact]
    public void Polling_ReadsAgainOnlyAfterTheLastResultIsApplied()
    {
        _gate.StartPolling();
        Assert.Single(_timers.Live);
        Assert.Equal(MicMutePassGate.PollInterval, _timers.Live.Single().Delay);

        _timers.FireAll();
        Assert.Equal(new[] { false }, _started);
        Assert.Empty(_timers.Live);

        _gate.Finish(toggle: false, () => { });
        Assert.Single(_timers.Live);
    }

    [Fact]
    public void Polling_WaitsWhileAToggleRuns()
    {
        _gate.StartPolling();
        _gate.RequestToggle();

        Assert.Empty(_timers.Live);
        Assert.Equal(new[] { true }, _started);

        _gate.Finish(toggle: true, () => { });
        Assert.Single(_timers.Live);
    }

    [Fact]
    public void StopPolling_CancelsTheNextReadAndDropsOneOnItsWay()
    {
        _gate.StartPolling();
        _timers.FireAll();
        _gate.StopPolling();

        var applied = 0;
        _gate.Finish(toggle: false, () => applied++);

        Assert.Equal(0, applied);
        Assert.Empty(_timers.Live);
        Assert.False(_gate.IsBusy);
    }

    [Fact]
    public void ToggleResult_IsAppliedEvenWhenTheLightWasHidden()
    {
        _gate.RequestToggle();
        _gate.StopPolling();

        var applied = 0;
        _gate.Finish(toggle: true, () => applied++);

        Assert.Equal(1, applied);
    }

    [Fact]
    public void Close_DropsLateResultsAndStartsNothing()
    {
        _gate.StartPolling();
        _gate.RequestToggle();
        _gate.RequestToggle();
        _gate.Close();

        var applied = 0;
        _gate.Finish(toggle: true, () => applied++);
        _gate.RequestToggle();
        _gate.StartPolling();

        Assert.Equal(0, applied);
        Assert.Equal(new[] { true }, _started);
        Assert.Empty(_timers.Live);
    }
}
