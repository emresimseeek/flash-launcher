using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class KeyVisualizerTests
{
    [Fact]
    public void ShortcutsOnly_FiltersBareLettersAndAcceptsShortcutsAndSpecialKeys()
    {
        var driver = new FakeDriver();
        var model = new KeyVisualizerModel();

        Assert.False(model.IsEnabled);
        Assert.Equal(KeyVisualizerMode.ShortcutsOnly, model.Mode);
        Assert.True(model.Toggle(driver));

        // Bare letter must NEVER be shown in ShortcutsOnly mode.
        var bareA = new KeystrokeInput("A", Ctrl: false, Shift: false, Alt: false, Win: false, IsSpecialKey: false);
        Assert.False(model.RecordKey(bareA, isProtected: false, nowMs: 1_000, driver));
        Assert.Empty(model.Capsules);

        // Modifier shortcut is accepted.
        var ctrlC = new KeystrokeInput("C", Ctrl: true, Shift: false, Alt: false, Win: false, IsSpecialKey: false);
        Assert.True(model.RecordKey(ctrlC, isProtected: false, nowMs: 1_100, driver));
        Assert.Single(model.Capsules);
        Assert.Equal("Ctrl+C", model.Capsules[0].FormatDisplay());

        // Special key (Esc / F5 / Enter) is accepted.
        var esc = new KeystrokeInput("Esc", Ctrl: false, Shift: false, Alt: false, Win: false, IsSpecialKey: true);
        Assert.True(model.RecordKey(esc, isProtected: false, nowMs: 1_200, driver));
        Assert.Equal(2, model.Capsules.Count);
        Assert.Equal("Esc", model.Capsules[1].FormatDisplay());
    }

    [Fact]
    public void SensitiveWindowShield_MasksAllKeysEvenInAllKeysMode()
    {
        var driver = new FakeDriver();
        var model = new KeyVisualizerModel();
        Assert.True(model.Enable(driver));
        Assert.Equal(KeyVisualizerMode.AllKeys, model.ToggleMode(driver));

        Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle("1Password - Vault"));
        Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle("Sign In - InPrivate"));
        Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle("Bitwarden Authenticator"));
        Assert.False(KeyVisualizerModel.IsSensitiveWindowTitle("Visual Studio Code - README.md"));

        var bareP = new KeystrokeInput("P", Ctrl: false, Shift: false, Alt: false, Win: false, IsSpecialKey: false);
        Assert.True(model.RecordKey(bareP, KeyVisualizerModel.IsSensitiveWindowTitle("Visual Studio Code"), nowMs: 1_000, driver));
        Assert.Single(model.Capsules);
        Assert.False(model.IsProtectedActive);

        // Entering a password manager window immediately clears capsules and activates [Protected].
        Assert.True(model.RecordKey(bareP, KeyVisualizerModel.IsSensitiveWindowTitle("1Password - Vault"), nowMs: 1_200, driver));
        Assert.Empty(model.Capsules);
        Assert.True(model.IsProtectedActive);
        Assert.Contains("[Protected]", model.FormatSummary());
    }

    [Fact]
    public void RepeatMergingCapsuleCapAndExpiry_WorkDeterministically()
    {
        var driver = new FakeDriver();
        var model = new KeyVisualizerModel();
        Assert.True(model.Enable(driver));

        var ctrlC = new KeystrokeInput("C", Ctrl: true, Shift: false, Alt: false, Win: false, IsSpecialKey: false);
        Assert.True(model.RecordKey(ctrlC, isProtected: false, nowMs: 1_000, driver));
        Assert.True(model.RecordKey(ctrlC, isProtected: false, nowMs: 1_100, driver));
        Assert.True(model.RecordKey(ctrlC, isProtected: false, nowMs: 1_200, driver));
        Assert.Single(model.Capsules);
        Assert.Equal("Ctrl+C \u00D73", model.Capsules[0].FormatDisplay());

        // Cap at 4 capsules.
        foreach (var (key, t) in new[] { ("V", 1_300L), ("Z", 1_400L), ("Y", 1_500L), ("S", 1_600L) })
        {
            var combo = new KeystrokeInput(key, Ctrl: true, Shift: false, Alt: false, Win: false, IsSpecialKey: false);
            Assert.True(model.RecordKey(combo, isProtected: false, nowMs: t, driver));
        }
        Assert.Equal(KeyVisualizerMetrics.MaxCapsules, model.Capsules.Count);
        Assert.Equal("Ctrl+V", model.Capsules[0].FormatDisplay());
        Assert.Equal("Ctrl+S", model.Capsules[^1].FormatDisplay());

        // Prune after 1,600 ms fade duration.
        Assert.True(model.PruneExpired(1_300 + KeyVisualizerMetrics.FadeDurationMs, driver));
        Assert.Equal(3, model.Capsules.Count);
        Assert.True(model.PruneExpired(1_600 + KeyVisualizerMetrics.FadeDurationMs, driver));
        Assert.Empty(model.Capsules);

        model.Shutdown(driver);
        Assert.False(model.IsEnabled);
        Assert.Equal(1, driver.StopCalls);
    }

    [Fact]
    public void ActionsAndBounds_MatchShortcutsAndDockBottomCenter()
    {
        var actions = KeyVisualizerAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(KeyVisualizerActionKind.Toggle, KeyVisualizerAction.Match(actions[0]));
        Assert.Equal('K', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(KeyVisualizerActionKind.ToggleMode, KeyVisualizerAction.Match(actions[1]));

        var bounds = KeyVisualizerModel.BottomCenterBounds(new KeyVisualizerBounds(0, 0, 1920, 1080));
        Assert.Equal(690, bounds.X);
        Assert.Equal(988, bounds.Y);
        Assert.Equal(540, bounds.Width);
        Assert.Equal(56, bounds.Height);
    }

    private sealed class FakeDriver : IKeyVisualizerDriver
    {
        public int StartCalls { get; private set; }

        public int RefreshCalls { get; private set; }

        public int StopCalls { get; private set; }

        public bool StartHook()
        {
            StartCalls++;
            return true;
        }

        public void RefreshHud() => RefreshCalls++;

        public void StopHook() => StopCalls++;
    }
}
