using Flash.Kit.NowPlaying;

namespace Flash.Kit.Tests;

/// <summary>An output device the tests script: it never touches a real one, and records every write.</summary>
internal sealed class FakeOutput : IMediaOutput
{
    private int _reads;

    public MediaOutputRead Device { get; set; } = new(0.5f, false, true, "Speakers");

    public List<string> Writes { get; } = [];

    public List<string> Watch { get; } = [];

    public int Reads => Volatile.Read(ref _reads);

    public bool RefusesVolume { get; set; }

    public bool RefusesMute { get; set; }

    public event Action<MediaOutputLevel?>? Changed;

    public MediaOutputRead Read()
    {
        Interlocked.Increment(ref _reads);
        return Device;
    }

    public bool SetVolume(float level)
    {
        Writes.Add($"volume {level.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture)}");
        if (RefusesVolume)
        {
            return false;
        }
        Device = Device with { Volume = level };
        return true;
    }

    public bool SetMuted(bool muted)
    {
        Writes.Add($"mute {muted}");
        if (RefusesMute)
        {
            return false;
        }
        Device = Device with { IsMuted = muted };
        return true;
    }

    public void StartWatching() => Watch.Add("start");

    public void StopWatching() => Watch.Add("stop");

    /// <summary>Another app changed the level: the notice carries it, as Core Audio's does.</summary>
    public void LevelElsewhere(float volume, bool muted)
    {
        Device = Device with { Volume = volume, IsMuted = muted };
        Changed?.Invoke(new MediaOutputLevel(volume, muted));
    }

    /// <summary>The device itself changed (another default, or a new name): the notice carries nothing.</summary>
    public void DeviceElsewhere(MediaOutputRead device)
    {
        Device = device;
        Changed?.Invoke(null);
    }

    /// <summary>A notice as it arrives from any thread.</summary>
    public void Raise(MediaOutputLevel? level) => Changed?.Invoke(level);
}

/// <summary>The Media Controller's volume, mute and output bar.</summary>
public sealed class MediaOutputTests
{
    private readonly FakeOutput _output = new();
    private readonly FakeUi _ui = new();

    private MediaOutputModel Model() => new(_output, _ui.Post);

    private MediaOutputModel Opened()
    {
        var model = Model();
        model.Open();
        return model;
    }

    [Theory]
    [InlineData(0.5f, false, "50%", false, 0.5f)]
    [InlineData(0.3f, false, "30%", false, 0.3f)]
    [InlineData(0.45f, false, "45%", false, 0.45f)]
    [InlineData(0.001f, false, "0%", true, 0.001f)]
    [InlineData(0.0011f, false, "0%", false, 0.0011f)]
    [InlineData(0.8f, true, "Mute", true, 0.8f)]
    [InlineData(1.7f, false, "100%", false, 1f)]
    [InlineData(-0.2f, false, "0%", true, 0f)]
    public void TheBarReadsAsTheMacsDoes(float volume, bool muted, string label, bool silent, float fraction)
    {
        var bar = MediaOutputModel.BarOf(new MediaOutputRead(volume, muted, true, "Speakers"));
        Assert.Equal(label, bar.Percent);
        Assert.Equal(silent, bar.IsSilent);
        Assert.Equal(muted, bar.IsMuted);
        Assert.True(bar.CanSetVolume);
        Assert.Equal((double)fraction, bar.Fraction);
        Assert.Equal("Speakers", bar.Device);
    }

    [Fact]
    public void WithoutADeviceTheBarIsADisabledDashUnderTheGenericName()
    {
        var bar = MediaOutputModel.BarOf(MediaOutputRead.None);
        Assert.False(bar.CanSetVolume);
        Assert.Equal(MediaOutputModel.UnknownLabel, bar.Percent);
        Assert.True(bar.IsSilent);
        Assert.Equal(0d, bar.Fraction);
        Assert.Equal(MediaOutputModel.SystemOutput, bar.Device);
        Assert.Equal(MediaOutputModel.SystemOutput, MediaOutputModel.BarOf(new MediaOutputRead(0.2f, false, true, "  ")).Device);
    }

    [Fact]
    public void TheDeviceIsReadAndWatchedOnlyWhileTheSurfaceShows()
    {
        var model = Model();
        Assert.Equal(0, _output.Reads);
        model.Open();
        model.Open();
        Assert.Equal(1, _output.Reads);
        Assert.Equal("50%", model.Bar.Percent);
        model.Close();
        model.Close();
        Assert.Equal(["start", "stop"], _output.Watch);
    }

    [Fact]
    public void LevelNoticesFromManyThreadsAtOnceDrawOnceWithoutARead()
    {
        var model = Opened();
        var changes = 0;
        model.Changed += () => changes++;
        RaiseFromThreads(new MediaOutputLevel(0.3f, true));
        Assert.Equal(0, changes);
        _ui.Drain();
        Assert.Equal(1, changes);
        Assert.Equal(1, _output.Reads);
        Assert.Equal("Mute", model.Bar.Percent);
        Assert.Equal((double)0.3f, model.Bar.Fraction);
        Assert.Equal("Speakers", model.Bar.Device);
    }

    [Fact]
    public void DeviceNoticesFromManyThreadsAtOnceReadTheDeviceOnce()
    {
        var model = Opened();
        var changes = 0;
        model.Changed += () => changes++;
        _output.Device = new MediaOutputRead(0.7f, false, true, "Headphones");
        RaiseFromThreads(null);
        _ui.Drain();
        Assert.Equal(1, changes);
        Assert.Equal(2, _output.Reads);
        Assert.Equal("Headphones", model.Bar.Device);
        Assert.Equal("70%", model.Bar.Percent);
    }

    [Fact]
    public void ADeviceChangeInTheSameTurnWinsOverALevel()
    {
        var model = Opened();
        _output.LevelElsewhere(0.2f, false);
        _output.DeviceElsewhere(new MediaOutputRead(0.9f, false, true, "Headphones"));
        _ui.Drain();
        Assert.Equal(2, _output.Reads);
        Assert.Equal("90%", model.Bar.Percent);
        Assert.Equal("Headphones", model.Bar.Device);
    }

    [Fact]
    public void ANoticeQueuedBeforeTheSurfaceClosedAndOpenedAgainReadsNothingMore()
    {
        var model = Opened();
        _output.DeviceElsewhere(new MediaOutputRead(0.6f, false, true, "Speakers"));
        model.Close();
        model.Open();
        Assert.Equal(2, _output.Reads);
        var changes = 0;
        model.Changed += () => changes++;
        _ui.Drain();
        Assert.Equal(2, _output.Reads);
        Assert.Equal(0, changes);
        Assert.Equal("60%", model.Bar.Percent);
    }

    [Fact]
    public void ANoticeAfterTheSurfaceClosedReadsNothing()
    {
        var model = Opened();
        model.Close();
        _output.DeviceElsewhere(new MediaOutputRead(0.9f, false, true, "Speakers"));
        _output.LevelElsewhere(0.1f, false);
        _ui.Drain();
        Assert.Equal(1, _output.Reads);
        Assert.Equal("50%", model.Bar.Percent);
    }

    [Fact]
    public void ADragWritesOnlyTheLatestLevelOncePerUiTurnAndItsLastOnRelease()
    {
        var model = Opened();
        model.DragVolume(0.2);
        model.DragVolume(0.4);
        model.DragVolume(0.6);
        Assert.Empty(_output.Writes);
        _ui.Drain();
        Assert.Equal(["volume 0.60"], _output.Writes);
        model.DragVolume(0.7);
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal(["volume 0.60", "volume 0.70"], _output.Writes);
        _ui.Drain();
        Assert.Equal(["volume 0.60", "volume 0.70"], _output.Writes);
        Assert.Equal("70%", model.Bar.Percent);
        Assert.Equal(1, _output.Reads);
    }

    [Fact]
    public void ADragClampsAndUnmutesAsTheMacsSliderDoes()
    {
        _output.Device = new MediaOutputRead(0.4f, true, true, "Speakers");
        var model = Opened();
        model.DragVolume(1.4);
        _ui.Drain();
        model.DragVolume(-1);
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal(["volume 1.00", "mute False", "volume 0.00"], _output.Writes);
        Assert.False(model.Bar.IsMuted);
        Assert.True(model.Bar.IsSilent);
    }

    [Fact]
    public void ADragTriesToUnmuteOnceAndTheNextDragTriesAgain()
    {
        _output.Device = new MediaOutputRead(0.4f, true, true, "Speakers");
        _output.RefusesMute = true;
        var model = Opened();
        model.DragVolume(0.5);
        _ui.Drain();
        model.DragVolume(0.6);
        _ui.Drain();
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal(["volume 0.50", "mute False", "volume 0.60"], _output.Writes);
        Assert.True(model.Bar.IsMuted);

        model.DragVolume(0.7);
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal("mute False", _output.Writes[^1]);
        Assert.Equal(2, _output.Writes.Count(w => w == "mute False"));
    }

    [Fact]
    public void AZeroVolumeKeepsTheMuteStateAsItIs()
    {
        _output.Device = new MediaOutputRead(0.4f, true, true, "Speakers");
        var model = Opened();
        model.DragVolume(0);
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal(["volume 0.00"], _output.Writes);
        Assert.True(model.Bar.IsMuted);
    }

    [Fact]
    public void ARefusedDragStopsWritingAndReadsTheDeviceOnceOnRelease()
    {
        var model = Opened();
        _output.RefusesVolume = true;
        model.DragVolume(0.2);
        _ui.Drain();
        model.DragVolume(0.4);
        model.DragVolume(0.6);
        _ui.Drain();
        Assert.Equal(["volume 0.20"], _output.Writes);
        Assert.Equal(1, _output.Reads);

        Assert.Equal(MediaOutputModel.NoVolumeText, model.EndVolumeDrag());
        Assert.Equal(["volume 0.20"], _output.Writes);
        Assert.Equal(2, _output.Reads);
        Assert.Equal("50%", model.Bar.Percent);
        _ui.Drain();
        Assert.Equal(2, _output.Reads);
    }

    [Fact]
    public void AClosedSurfaceDropsTheDragsUnwrittenLevel()
    {
        var model = Opened();
        model.DragVolume(0.3);
        model.Close();
        _ui.Drain();
        Assert.Null(model.EndVolumeDrag());
        Assert.Empty(_output.Writes);
    }

    [Fact]
    public void MuteTogglesAndARefusalLeavesTheMacsLine()
    {
        var model = Opened();
        Assert.Null(model.ToggleMute());
        Assert.True(model.Bar.IsMuted);
        Assert.Null(model.ToggleMute());
        Assert.False(model.Bar.IsMuted);

        _output.RefusesMute = true;
        Assert.Equal(MediaOutputModel.NoMuteText, model.ToggleMute());
        Assert.Equal(2, _output.Reads);
    }

    [Fact]
    public void AnOutputWithoutVolumeOrMuteWritesNothing()
    {
        _output.Device = MediaOutputRead.None;
        var model = Opened();
        model.DragVolume(0.5);
        _ui.Drain();
        Assert.Null(model.EndVolumeDrag());
        Assert.Equal(MediaOutputModel.NoMuteText, model.ToggleMute());
        Assert.Empty(_output.Writes);
    }

    // Eight threads wait at one barrier, then each raises the notice, as Core Audio's threads may.
    private void RaiseFromThreads(MediaOutputLevel? level)
    {
        const int threads = 8;
        using var start = new Barrier(threads);
        var raisers = Enumerable.Range(0, threads).Select(_ => new Thread(() =>
        {
            start.SignalAndWait();
            _output.Raise(level);
        })).ToList();
        raisers.ForEach(t => t.Start());
        raisers.ForEach(t => t.Join());
    }
}
