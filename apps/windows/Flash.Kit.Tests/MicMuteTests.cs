using Flash.Kit.Audio;

namespace Flash.Kit.Tests;

public sealed class MicMuteTests
{
    private sealed class FakeDriver : IMicMuteDriver
    {
        private readonly List<(string Id, bool Muted)> _endpoints = [];

        public FakeDriver(params (string Id, bool Muted)[] endpoints) => _endpoints.AddRange(endpoints);

        public bool FailRead { get; set; }
        public HashSet<string> FailSet { get; } = new(StringComparer.Ordinal);
        public HashSet<string> FailUnmute { get; } = new(StringComparer.Ordinal);
        public HashSet<string> MutedBehindOurBack { get; } = new(StringComparer.Ordinal);
        public int SetPasses { get; private set; }

        public bool IsMuted(string id) => _endpoints.Single(e => e.Id == id).Muted;

        public void Change(string id, bool muted)
        {
            var i = _endpoints.FindIndex(e => e.Id == id);
            _endpoints[i] = (id, muted);
        }

        public void Plug(string id, bool muted) => _endpoints.Add((id, muted));

        public void Unplug(string id) => _endpoints.RemoveAll(e => e.Id == id);

        public MicMuteSnapshot? Read() =>
            FailRead ? null : new MicMuteSnapshot(_endpoints.Select(e => new MicEndpoint(e.Id, e.Muted)).ToList());

        public IReadOnlyDictionary<string, MicSetOutcome> SetMuted(IReadOnlyCollection<string> ids, bool muted)
        {
            SetPasses++;
            foreach (var id in MutedBehindOurBack)
            {
                Change(id, true);
            }
            MutedBehindOurBack.Clear();
            var outcomes = new Dictionary<string, MicSetOutcome>(StringComparer.Ordinal);
            foreach (var id in ids)
            {
                var i = _endpoints.FindIndex(e => e.Id == id);
                if (i < 0)
                {
                    continue;
                }
                if (FailSet.Contains(id) || (!muted && FailUnmute.Contains(id)))
                {
                    outcomes[id] = MicSetOutcome.Failed;
                    continue;
                }
                outcomes[id] = _endpoints[i].Muted == muted ? MicSetOutcome.Unchanged : MicSetOutcome.Changed;
                _endpoints[i] = (id, muted);
            }
            return outcomes;
        }
    }

    private sealed class FakeIndicator : IMicMuteIndicator
    {
        public string? ShownMutedLabel { get; private set; }
        public string? ShownLiveLabel { get; private set; }
        public int Calls { get; private set; }
        public int HideCalls { get; private set; }

        public void ShowMuted(string label)
        {
            Calls++;
            ShownMutedLabel = label;
            ShownLiveLabel = null;
        }

        public void ShowLiveTransient(string label)
        {
            Calls++;
            ShownLiveLabel = label;
            ShownMutedLabel = null;
        }

        public void Hide()
        {
            Calls++;
            HideCalls++;
            ShownMutedLabel = null;
            ShownLiveLabel = null;
        }
    }

    [Fact]
    public void Toggle_MutesEveryActiveMicrophoneAndShowsTheMutedLight()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();

        Assert.True(model.Toggle(driver, indicator));

        Assert.True(driver.IsMuted("mic-a"));
        Assert.True(driver.IsMuted("mic-b"));
        Assert.True(model.IsMuted);
        Assert.True(model.DidFlashMute);
        Assert.Equal("MIC MUTED", indicator.ShownMutedLabel);
        Assert.Equal("Mic Muted \u00B7 all 2 microphones", model.FormatSummary());
    }

    [Fact]
    public void Unmute_RestoresOnlyTheMicrophonesFlashMuted()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-user", true));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();

        Assert.True(model.Toggle(driver, indicator));
        Assert.True(model.Toggle(driver, indicator));

        Assert.False(driver.IsMuted("mic-a"));
        Assert.True(driver.IsMuted("mic-user"));
        Assert.False(model.IsMuted);
        Assert.False(model.DidFlashMute);
        Assert.Equal("MIC LIVE", indicator.ShownLiveLabel);
        Assert.Equal("Mic Live \u00B7 1 of 2 microphones live", model.FormatSummary());
    }

    [Fact]
    public void Unmute_WithNothingFlashMuted_UnmutesEveryMicrophone()
    {
        var driver = new FakeDriver(("mic-a", true), ("mic-b", true));
        var model = new MicMuteModel();

        Assert.True(model.Toggle(driver, new FakeIndicator()));

        Assert.False(driver.IsMuted("mic-a"));
        Assert.False(driver.IsMuted("mic-b"));
        Assert.False(model.IsMuted);
    }

    [Fact]
    public void Mute_DoesNotClaimAMicrophoneThatWasMutedElsewhereMeanwhile()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        driver.MutedBehindOurBack.Add("mic-b");
        var model = new MicMuteModel();

        Assert.True(model.Toggle(driver, new FakeIndicator()));
        Assert.True(model.Toggle(driver, new FakeIndicator()));

        Assert.False(driver.IsMuted("mic-a"));
        Assert.True(driver.IsMuted("mic-b"));
    }

    [Fact]
    public void PartialMuteFailure_RollsBackAndReportsLive()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        driver.FailSet.Add("mic-b");
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();

        Assert.False(model.Toggle(driver, indicator));

        Assert.False(driver.IsMuted("mic-a"));
        Assert.False(model.IsMuted);
        Assert.False(model.DidFlashMute);
        Assert.Null(indicator.ShownMutedLabel);
        Assert.Equal("MIC LIVE", indicator.ShownLiveLabel);
        Assert.Equal("Could not mute every microphone", model.LastError);
        Assert.Equal("Mic Live \u00B7 Could not mute every microphone", model.FormatSummary());
    }

    [Fact]
    public void FailedRollback_KeepsTheMutedMicrophoneOwnedSoItIsRestoredLater()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        driver.FailSet.Add("mic-b");
        driver.FailUnmute.Add("mic-a");
        var model = new MicMuteModel();

        Assert.False(model.Toggle(driver, new FakeIndicator()));
        Assert.True(driver.IsMuted("mic-a"));
        Assert.True(model.DidFlashMute);
        Assert.False(model.IsMuted);

        driver.FailSet.Clear();
        driver.FailUnmute.Clear();
        Assert.True(model.Toggle(driver, new FakeIndicator()));
        Assert.True(model.IsMuted);
        Assert.True(model.Toggle(driver, new FakeIndicator()));
        Assert.False(driver.IsMuted("mic-a"));
        Assert.False(driver.IsMuted("mic-b"));
    }

    [Fact]
    public void Poll_ExternalUnmuteClearsTheMutedLight()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, indicator));

        driver.Change("mic-b", false);
        Assert.True(model.Poll(driver, indicator));

        Assert.False(model.IsMuted);
        Assert.Null(indicator.ShownMutedLabel);
        Assert.Equal("MIC LIVE", indicator.ShownLiveLabel);

        // The headset button unmuted mic-b, so the next toggle mutes it again and the one after restores both.
        Assert.True(model.Toggle(driver, indicator));
        Assert.True(model.Toggle(driver, indicator));
        Assert.False(driver.IsMuted("mic-a"));
        Assert.False(driver.IsMuted("mic-b"));
    }

    [Fact]
    public void Poll_ExternalUnmuteDropsThatMicrophoneFromWhatFlashRestores()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, new FakeIndicator()));

        driver.Change("mic-a", false);
        driver.Change("mic-b", false);
        Assert.True(model.Poll(driver, new FakeIndicator()));

        Assert.False(model.DidFlashMute);
        Assert.Equal("Mic Live \u00B7 2 microphones", model.FormatSummary());
    }

    [Fact]
    public void Poll_WithoutChange_LeavesTheLightAlone()
    {
        var driver = new FakeDriver(("mic-a", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, indicator));
        var calls = indicator.Calls;

        Assert.False(model.Poll(driver, indicator));

        Assert.Equal(calls, indicator.Calls);
        Assert.Equal("MIC MUTED", indicator.ShownMutedLabel);
    }

    [Fact]
    public void Poll_NewLiveMicrophoneClearsTheMutedLight()
    {
        var driver = new FakeDriver(("mic-a", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, indicator));

        driver.Plug("usb-mic", false);
        Assert.True(model.Poll(driver, indicator));

        Assert.False(model.IsMuted);
        Assert.Equal("MIC LIVE", indicator.ShownLiveLabel);
        Assert.True(model.DidFlashMute);
    }

    [Fact]
    public void Poll_StillAllMutedAfterAnUnplug_DoesNotShowTheLightAgain()
    {
        var driver = new FakeDriver(("mic-a", false), ("mic-b", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, indicator));
        var calls = indicator.Calls;

        driver.Unplug("mic-b");
        Assert.False(model.Poll(driver, indicator));

        Assert.True(model.IsMuted);
        Assert.Equal(1, model.ActiveCount);
        Assert.Equal(calls, indicator.Calls);
        Assert.Equal("MIC MUTED", indicator.ShownMutedLabel);
    }

    [Fact]
    public void UnpluggedMicrophoneFlashMuted_IsStillRestoredWhenItReturns()
    {
        var driver = new FakeDriver(("mic-a", false), ("usb-mic", false));
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, new FakeIndicator()));

        driver.Unplug("usb-mic");
        Assert.False(model.Poll(driver, new FakeIndicator()));
        driver.Plug("usb-mic", true);
        Assert.False(model.Poll(driver, new FakeIndicator()));
        Assert.True(model.Toggle(driver, new FakeIndicator()));

        Assert.False(driver.IsMuted("mic-a"));
        Assert.False(driver.IsMuted("usb-mic"));
    }

    [Fact]
    public void UnreadableState_NeverClaimsMuted()
    {
        var driver = new FakeDriver(("mic-a", false));
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();
        Assert.True(model.Toggle(driver, indicator));

        driver.FailRead = true;
        Assert.True(model.Poll(driver, indicator));

        Assert.False(model.IsMuted);
        Assert.False(model.HasDevice);
        Assert.Null(indicator.ShownMutedLabel);
        Assert.Equal("Could not read microphone state", model.FormatSummary());

        var unknown = MicMuteOps.Unknown(model.OwnedSnapshot(), MicMuteOp.None);
        Assert.False(model.Apply(unknown, indicator));
        Assert.False(model.IsMuted);
    }

    [Fact]
    public void MissingMicrophone_FailsSafelyAndHidesTheLight()
    {
        var driver = new FakeDriver();
        var indicator = new FakeIndicator();
        var model = new MicMuteModel();

        Assert.False(model.Toggle(driver, indicator));

        Assert.False(model.HasDevice);
        Assert.Equal("No microphone detected", model.FormatSummary());
        Assert.Equal(1, indicator.HideCalls);
        Assert.Equal(0, driver.SetPasses);
    }

    [Fact]
    public void RestoreTargets_PreferOwnedAndFallBackToEveryMutedMicrophone()
    {
        var snapshot = new MicMuteSnapshot(
            [new MicEndpoint("mic-a", true), new MicEndpoint("mic-b", true), new MicEndpoint("mic-c", false)]);

        Assert.Equal(new[] { "mic-b" }, MicMuteOps.RestoreTargets(snapshot, new HashSet<string> { "mic-b", "gone" }));
        Assert.Equal(new[] { "mic-a", "mic-b" }, MicMuteOps.RestoreTargets(snapshot, new HashSet<string>()));
    }

    [Fact]
    public void Shutdown_HidesTheLight()
    {
        var indicator = new FakeIndicator();
        new MicMuteModel().Shutdown(indicator);
        Assert.Equal(1, indicator.HideCalls);
    }

    [Fact]
    public void TopCenterBoundsAndActionMatch_WorkCleanly()
    {
        var work = new MicMuteBounds(0, 0, 1920, 1040);
        var bounds = MicMuteModel.TopCenterBounds(work, scale: 1.0);
        Assert.Equal(220, bounds.Width);
        Assert.Equal(40, bounds.Height);
        Assert.Equal((1920 - 220) / 2, bounds.X);
        Assert.Equal(20, bounds.Y);

        var action = MicMuteAction.CreateRowAction();
        Assert.True(MicMuteAction.IsMatch(action));
        Assert.Equal("Toggle Microphone Mute", action.Title);
    }
}
