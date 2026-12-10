using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class VoiceNoteTests
{
    private sealed class FakeVoiceNoteDriver : IVoiceNoteDriver
    {
        public VoiceNoteStartResult StartResult { get; set; } = VoiceNoteStartResult.Started;
        public Action<string>? HypothesisCallback { get; private set; }
        public Action<string>? FinalizedCallback { get; private set; }
        public Action<bool>? CompletedCallback { get; private set; }
        public int StartCalls { get; private set; }
        public int StopCalls { get; private set; }
        public List<string> CopiedTexts { get; } = [];
        public List<(string Path, string Markdown)> ExportedFiles { get; } = [];

        public Task<VoiceNoteStartResult> StartListeningAsync(
            Action<string> onHypothesis,
            Action<string> onFinalized,
            Action<bool>? onCompleted = null,
            CancellationToken ct = default)
        {
            StartCalls++;
            HypothesisCallback = onHypothesis;
            FinalizedCallback = onFinalized;
            CompletedCallback = onCompleted;
            return Task.FromResult(StartResult);
        }

        public Task StopListeningAsync()
        {
            StopCalls++;
            return Task.CompletedTask;
        }

        public bool CopyTextToClipboard(string text)
        {
            CopiedTexts.Add(text);
            return true;
        }

        public Task<bool> WriteMarkdownFileAsync(string outputPath, string markdown, CancellationToken ct = default)
        {
            ExportedFiles.Add((outputPath, markdown));
            return Task.FromResult(true);
        }

        public bool OpenPrivacySettings() => true;
    }

    private sealed class FakeVoiceNoteHost : IVoiceNoteHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public async Task Runs_dictation_lifecycle_hypothesis_finalized_save_and_permission_states()
    {
        var ct = TestContext.Current.CancellationToken;
        var store = new InMemoryVoiceNoteStore();
        var host = new FakeVoiceNoteHost();
        var driver = new FakeVoiceNoteDriver();
        var model = new VoiceNoteModel(store);

        Assert.Equal(VoiceNoteState.Idle, model.State);
        model.Show(host);

        // Start listening
        Assert.True(await model.StartListeningAsync(driver, host, ct));
        Assert.Equal(VoiceNoteState.Listening, model.State);

        // Live hypothesis -> finalized -> second hypothesis -> stop flushes partial
        driver.HypothesisCallback!("hello");
        Assert.Equal("hello", model.PartialText);
        Assert.Equal("hello", model.CombinedDraftText);

        driver.FinalizedCallback!("Hello world.");
        Assert.Equal(string.Empty, model.PartialText);
        Assert.Equal("Hello world.", model.CommittedText);

        driver.HypothesisCallback!("Second sentence");
        await model.StopListeningAsync(driver, host);
        Assert.Equal(VoiceNoteState.Idle, model.State);
        Assert.Equal(1, driver.StopCalls);
        Assert.Equal("Hello world. Second sentence", model.CombinedDraftText);

        // Save note clears draft and persists
        var saved = model.SaveCurrentNote(new DateTimeOffset(2026, 12, 8, 16, 40, 0, TimeSpan.Zero), host);
        Assert.NotNull(saved);
        Assert.Single(model.Notes);
        Assert.Equal(string.Empty, model.CombinedDraftText);

        // PermissionDenied and Unavailable handling
        driver.StartResult = VoiceNoteStartResult.PermissionDenied;
        Assert.False(await model.StartListeningAsync(driver, host, ct));
        Assert.Equal(VoiceNoteState.PermissionRequired, model.State);

        driver.StartResult = VoiceNoteStartResult.Unavailable;
        Assert.False(await model.StartListeningAsync(driver, host, ct));
        Assert.Equal(VoiceNoteState.Unavailable, model.State);
    }

    [Fact]
    public async Task Atomic_store_quarantines_corrupt_files_enforces_50_note_cap_and_non_overwriting_md()
    {
        var ct = TestContext.Current.CancellationToken;
        var dir = Path.Combine(Path.GetTempPath(), "flash-voice-note-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "voice-notes.json");
            var store = new FileVoiceNoteStore(path);
            var host = new FakeVoiceNoteHost();
            var driver = new FakeVoiceNoteDriver();
            var model = new VoiceNoteModel(store);

            // Save 55 notes => capped at 50
            var baseTime = new DateTimeOffset(2026, 12, 8, 12, 0, 0, TimeSpan.Zero);
            for (var i = 0; i < 55; i++)
            {
                model.OnFinalized($"Note number {i}", host);
                _ = model.SaveCurrentNote(baseTime.AddMinutes(i), host);
            }
            Assert.Equal(VoiceNoteMetrics.MaxSavedNotes, model.Notes.Count);
            Assert.Equal("Note number 54", model.Notes[0].Text);

            // Reload from disk verifies atomic JSON roundtrip
            var reloaded = store.Load();
            Assert.Equal(VoiceNoteMetrics.MaxSavedNotes, reloaded.Count);
            Assert.Equal("Note number 54", reloaded[0].Text);

            // Corrupt JSON quarantined with .corrupt suffix
            File.WriteAllText(path, "{ broken json !!!");
            Assert.Empty(store.Load());
            Assert.True(File.Exists(path + ".corrupt"));

            // Collision-free Markdown export
            var now = new DateTimeOffset(2026, 12, 8, 16, 45, 10, TimeSpan.Zero);
            var existing = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var md1 = await model.ExportMarkdownAsync(dir, driver, now, host, existing.Contains, ct);
            Assert.NotNull(md1);
            Assert.EndsWith("flash-voice-note-20261208-164510.md", md1, StringComparison.OrdinalIgnoreCase);

            existing.Add(md1!);
            var md2 = await model.ExportMarkdownAsync(dir, driver, now, host, existing.Contains, ct);
            Assert.NotNull(md2);
            Assert.EndsWith("flash-voice-note-20261208-164510-2.md", md2, StringComparison.OrdinalIgnoreCase);
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch
            {
                // Ignore temp cleanup errors.
            }
        }
    }

    [Fact]
    public async Task Hide_and_shutdown_stop_mic_privacy_logs_clean_and_shortcut_is_conflict_free()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeVoiceNoteHost();
        var driver = new FakeVoiceNoteDriver();
        var model = new VoiceNoteModel(new InMemoryVoiceNoteStore());

        model.Show(host);
        Assert.True(await model.StartListeningAsync(driver, host, ct));
        driver.FinalizedCallback!("TopSecretAcquisitionPassword123 via ShureSM7B");

        // Negative privacy check: logs and summary MUST NEVER leak speech text, paths, or mic names
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("voice_note", logLine, StringComparison.Ordinal);
        Assert.Contains("state=Listening", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("TopSecretAcquisition", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ShureSM7B", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("TopSecretAcquisition", summary, StringComparison.OrdinalIgnoreCase);

        // Hide stops microphone immediately
        await model.HideAsync(driver, host);
        Assert.False(model.IsVisible);
        Assert.Equal(VoiceNoteState.Idle, model.State);
        Assert.Equal(1, driver.StopCalls);

        // Shutdown stops microphone immediately
        model.Show(host);
        Assert.True(await model.StartListeningAsync(driver, host, ct));
        await model.ShutdownAsync(driver);
        Assert.False(model.IsVisible);
        Assert.Equal(VoiceNoteState.Idle, model.State);
        Assert.Equal(2, driver.StopCalls);

        // Action mapping & conflict-free Ctrl+Alt+Shift+V shortcut
        var actions = VoiceNoteAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(VoiceNoteActionKind.ToggleHud, VoiceNoteAction.Match(actions[0]));
        Assert.Equal(VoiceNoteActionKind.ToggleDictation, VoiceNoteAction.Match(actions[1]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('V', Primary: true, Shift: true, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            ScreenRecorderAction.ToggleShortcut,
            ScrollStitcherAction.ToggleShortcut,
            TrayOrganizerAction.ToggleShortcut,
            new Shortcut('R', Primary: true, Shift: true, Alt: true),
            MonitorBrightnessAction.ToggleShortcut,
            AudioMixerAction.ToggleShortcut,
            FileLocksmithAction.ToggleShortcut,
            VisualSwitcherAction.ToggleShortcut,
            CameraMirrorAction.ToggleShortcut,
            BatteryHealthAction.ToggleShortcut,
            VideoToolsAction.ToggleShortcut,
            BluetoothHudAction.ToggleShortcut,
            AutoThemeAction.CreateRowActions()[0].Shortcut,
            AmbientNoiseAction.CreateRowActions()[0].Shortcut,
            QuickChecklistAction.CreateRowActions()[0].Shortcut,
            WorldClockAction.CreateRowActions()[0].Shortcut,
            ScreenDrawAction.CreateRowActions()[0].Shortcut,
            TeleprompterAction.CreateRowActions()[0].Shortcut,
            BreakCurtainAction.CreateRowActions()[0].Shortcut,
            CleanKeyboardAction.CreateRowActions()[0].Shortcut,
        };
        Assert.DoesNotContain(toggleShortcut, otherShortcuts);
    }

    [Fact]
    public async Task Session_completed_flushes_partial_text_and_transient_read_error_preserves_saved_notes()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeVoiceNoteHost();
        var driver = new FakeVoiceNoteDriver();
        var model = new VoiceNoteModel(new InMemoryVoiceNoteStore());

        model.Show(host);
        Assert.True(await model.StartListeningAsync(driver, host, ct));
        driver.HypothesisCallback!("trailing words");
        driver.CompletedCallback!(false);

        Assert.Equal(VoiceNoteState.Idle, model.State);
        Assert.Equal("trailing words", model.CommittedText);
        Assert.Equal(string.Empty, model.PartialText);

        var dir = Path.Combine(Path.GetTempPath(), "flash-voice-lock-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "voice-notes.json");
            var writerStore = new FileVoiceNoteStore(path);
            writerStore.Save([new VoiceNoteEntry("1", DateTimeOffset.UtcNow, "Important note")]);

            using (new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                var lockedStore = new FileVoiceNoteStore(path);
                Assert.Empty(lockedStore.Load());
                Assert.True(lockedStore.LastLoadHadTransientError);
                Assert.False(File.Exists(path + ".corrupt"));
                // Refuses to overwrite existing file while transient error flag is set
                lockedStore.Save([]);
            }

            var verifyStore = new FileVoiceNoteStore(path);
            var preserved = verifyStore.Load();
            Assert.Single(preserved);
            Assert.Equal("Important note", preserved[0].Text);
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch
            {
            }
        }
    }
}
