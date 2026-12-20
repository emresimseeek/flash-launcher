using System.Buffers.Binary;
using System.Text;
using Flash.Kit.Dictation;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

// The log spy is process-wide, so the test that reads it runs with nothing beside it.
[CollectionDefinition(nameof(LocalWhisperLogSpy), DisableParallelization = true)]
public sealed class LocalWhisperLogSpy;

[Collection(nameof(LocalWhisperLogSpy))]
public sealed class LocalWhisperTests : IDisposable
{
    private const string Spoken = "zqxSPOKENxqz secret words";
    private readonly string _dir;

    public LocalWhisperTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-whisper-{Guid.NewGuid():N}");
        _ = Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
            // A scanner may still hold a file; the temp folder is cleaned by the system.
        }
    }

    private WhisperSetup Ready() => new(@"C:\tools\whisper-cli.exe", @"C:\models\ggml-base.bin", "tr-TR");

    private LocalWhisperEngine Engine(FakeRecorder recorder, FakeRunner runner, Func<WhisperSetup>? setup = null) =>
        new(recorder, runner, setup ?? Ready, () => _dir, TimeSpan.FromSeconds(5));

    [Fact]
    public void The_wav_header_is_16k_mono_16_bit_pcm_with_patched_sizes()
    {
        using var stream = new MemoryStream();
        WavFile.WriteHeader(stream, 0);
        stream.Write(new byte[3200]);
        WavFile.Finish(stream);
        var bytes = stream.ToArray();

        Assert.Equal(WavFile.HeaderBytes + 3200, bytes.Length);
        Assert.Equal("RIFF", Encoding.ASCII.GetString(bytes, 0, 4));
        Assert.Equal(36u + 3200u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(4)));
        Assert.Equal("WAVEfmt ", Encoding.ASCII.GetString(bytes, 8, 8));
        Assert.Equal(1, BinaryPrimitives.ReadInt16LittleEndian(bytes.AsSpan(20)));
        Assert.Equal(1, BinaryPrimitives.ReadInt16LittleEndian(bytes.AsSpan(22)));
        Assert.Equal(16000, BinaryPrimitives.ReadInt32LittleEndian(bytes.AsSpan(24)));
        Assert.Equal(32000, BinaryPrimitives.ReadInt32LittleEndian(bytes.AsSpan(28)));
        Assert.Equal(16, BinaryPrimitives.ReadInt16LittleEndian(bytes.AsSpan(34)));
        Assert.Equal("data", Encoding.ASCII.GetString(bytes, 36, 4));
        Assert.Equal(3200u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(40)));

        Assert.Equal(0.0, WavFile.Level(new byte[8]));
        Assert.Equal(1.0, WavFile.Level([0x00, 0x80]), 3);
    }

    [Fact]
    public void The_program_is_found_in_the_model_folder_then_on_path()
    {
        var models = @"C:\models";
        var present = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        bool Exists(string p) => present.Contains(p);

        Assert.Null(WhisperBinary.Find(models, Exists, @"C:\bin;C:\other"));
        present.Add(@"C:\other\main.exe");
        Assert.Null(WhisperBinary.Find(models, Exists, @"C:\bin;C:\other"));
        present.Add(@"C:\other\whisper-cli.exe");
        Assert.Equal(@"C:\other\whisper-cli.exe", WhisperBinary.Find(models, Exists, @"C:\bin;relative;;C:\other"));
        present.Add(@"C:\models\bin\main.exe");
        Assert.Equal(@"C:\models\bin\main.exe", WhisperBinary.Find(models, Exists, @"C:\other"));
        present.Add(@"C:\models\whisper-cli.exe");
        Assert.Equal(@"C:\models\whisper-cli.exe", WhisperBinary.Find(models, Exists, null));
    }

    [Fact]
    public void Arguments_are_a_plain_list_with_timestamps_and_progress_off()
    {
        var args = WhisperBinary.Arguments(@"C:\m\ggml-base.bin", @"C:\t\a b.wav", "tr-TR", 64);
        Assert.Equal(
            ["-m", @"C:\m\ggml-base.bin", "-f", @"C:\t\a b.wav", "-l", "tr", "-t", "16", "-nt", "-np", "-bs", "1", "-bo", "1", "-fa"],
            args);
        Assert.Equal("auto", WhisperBinary.WhisperLanguage("auto"));
        Assert.Equal("auto", WhisperBinary.WhisperLanguage(null));
        Assert.Equal("en", WhisperBinary.WhisperLanguage("en_US"));
        Assert.Equal("1", WhisperBinary.Arguments("m", "w", "auto", 0)[7]);
        var prompted = WhisperBinary.Arguments("m", "w", "tr-TR", 4, "Türkçe ve İngilizce: Nginx, cache", 9.78);
        var list = prompted.ToList();
        Assert.Equal(576, int.Parse(list[list.IndexOf("-ac") + 1]));
        Assert.Null(WhisperBinary.AudioContextFrames(25.0));
        Assert.Equal(576, WhisperBinary.AudioContextFrames(9.78));
        Assert.Equal(128, WhisperBinary.AudioContextFrames(0.5));
        Assert.DoesNotContain("-ac", WhisperBinary.Arguments("m", "w", "tr-TR", 4, null, 25.0));
        var promptIdx = list.IndexOf("--prompt");
        Assert.True(promptIdx >= 0);
        Assert.Equal("Türkçe ve İngilizce: Nginx, cache", prompted[promptIdx + 1]);
    }

    [Fact]
    public void The_transcript_drops_non_speech_markers()
    {
        Assert.Equal("Hello there. How are you?", WhisperBinary.Transcript(" Hello there.\r\n[BLANK_AUDIO]\n How are you?\n(music)\n"));
        Assert.Equal("", WhisperBinary.Transcript("[BLANK_AUDIO]"));
        Assert.Equal("", WhisperBinary.Transcript(null));
    }

    [Fact]
    public async Task A_good_run_returns_the_text_and_deletes_the_recording()
    {
        var recorder = new FakeRecorder();
        var runner = new FakeRunner { Outcome = new ProcessOutcome(0, " " + Spoken + "\n", false) };
        var engine = Engine(recorder, runner);
        var lines = new List<string>();
        Flash.Kit.Support.AppLog.Spy = line =>
        {
            lock (lines)
            {
                lines.Add(line);
            }
        };
        try
        {
            Assert.True(await engine.StartAsync(_ => { }, TestContext.Current.CancellationToken));
            var wav = engine.RecordingPath!;
            Assert.True(File.Exists(wav));
            Assert.StartsWith(_dir, wav, StringComparison.OrdinalIgnoreCase);

            Assert.Equal(Spoken, await engine.StopAsync());
            Assert.False(File.Exists(wav));
            Assert.Null(engine.RecordingPath);
            Assert.Equal(["start", "stop"], recorder.Calls);
            var run = runner.Runs.Single();
            Assert.Equal(@"C:\tools\whisper-cli.exe", run.File);
            Assert.Contains(wav, run.Arguments);
            Assert.True(run.WavExisted);
            Assert.Null(engine.LastError);
        }
        finally
        {
            Flash.Kit.Support.AppLog.Spy = null;
        }
        lock (lines)
        {
            Assert.All(lines, l => Assert.DoesNotContain("SPOKEN", l, StringComparison.OrdinalIgnoreCase));
        }
    }

    [Theory]
    [InlineData(1, false, false)]
    [InlineData(0, true, false)]
    [InlineData(0, false, true)]
    public async Task Failures_timeouts_and_crashes_still_delete_the_recording(int exit, bool timedOut, bool throws)
    {
        var runner = new FakeRunner { Outcome = new ProcessOutcome(exit, Spoken, timedOut), Throws = throws };
        var engine = Engine(new FakeRecorder(), runner);
        Assert.True(await engine.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        var wav = engine.RecordingPath!;

        Assert.Equal("", await engine.StopAsync());
        Assert.False(File.Exists(wav));
        Assert.NotNull(engine.LastError);
        Assert.DoesNotContain("SPOKEN", engine.LastError, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task Cancel_and_a_failed_microphone_delete_the_recording()
    {
        var engine = Engine(new FakeRecorder(), new FakeRunner());
        Assert.True(await engine.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        var wav = engine.RecordingPath!;
        await engine.CancelAsync();
        Assert.False(File.Exists(wav));

        var deaf = Engine(new FakeRecorder { Opens = false }, new FakeRunner());
        Assert.False(await deaf.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Null(deaf.RecordingPath);
        Assert.Empty(Directory.GetFiles(_dir));
    }

    [Fact]
    public async Task A_missing_program_or_model_is_explained_and_records_nothing()
    {
        var recorder = new FakeRecorder();
        var noBinary = Engine(recorder, new FakeRunner(), () => Ready() with { Binary = null });
        Assert.False(await noBinary.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Equal(LocalWhisperEngine.MissingBinaryText, noBinary.LastError);

        var noModel = Engine(recorder, new FakeRunner(), () => Ready() with { Model = null });
        Assert.False(await noModel.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Equal(LocalWhisperEngine.MissingModelText, noModel.LastError);
        Assert.Empty(recorder.Calls);

        Assert.Equal(LocalWhisperEngine.MissingBinaryText, DictationPageModel.LocalWhisperNote(null, modelInstalled: true));
        Assert.Equal(LocalWhisperEngine.MissingModelText, DictationPageModel.LocalWhisperNote(@"C:\w\whisper-cli.exe", modelInstalled: false));
        Assert.Contains("whisper-cli.exe on this PC", DictationPageModel.LocalWhisperNote(@"C:\w\whisper-cli.exe", modelInstalled: true), StringComparison.Ordinal);
    }

    [Fact]
    public async Task The_router_follows_the_setting_per_start_and_stops_the_engine_that_started()
    {
        var system = new FakeEngine { Transcript = "from system" };
        var local = new FakeEngine { Transcript = "from local" };
        var setting = DictationValues.WhisperLocal;
        var router = new DictationEngineRouter(system, () => local, () => setting);

        Assert.True(await router.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        setting = DictationValues.SystemSpeech;
        Assert.Equal("from local", await router.StopAsync());
        Assert.Null(router.Active);

        Assert.True(await router.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Same(system, router.Active);
        await router.CancelAsync();
        Assert.Equal(["start", "cancel"], system.Calls);
        Assert.Equal(["start", "stop"], local.Calls);

        local.Starts = false;
        setting = DictationValues.WhisperLocal;
        Assert.False(await router.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Null(router.Active);
        Assert.Equal("", await router.StopAsync());
    }

    [Fact]
    public async Task Game_mode_and_an_unready_local_engine_stop_dictation_before_it_records()
    {
        var engine = new FakeEngine();
        var output = new FakeOutput();
        var lines = new List<string>();
        var game = true;
        string? refusal = null;
        var controller = new DictationController(engine, new MediaOutputDucker(output), new FakeSurface(),
            _ => """{"text":"","style":"raw"}""", (_, _) => "", () => "notepad.exe", () => new DictationSettings(), lines.Add,
            localRuntimeAvailable: true, engineCheck: () => refusal, gameModeActive: () => game);

        Assert.False(await controller.StartAsync(DictationTarget.Cursor));
        Assert.Equal(DictationController.GameModeText, lines[^1]);
        Assert.Empty(engine.Calls);
        Assert.Empty(output.Writes);

        game = false;
        refusal = LocalWhisperEngine.MissingModelText;
        Assert.False(await controller.StartAsync(DictationTarget.Cursor));
        Assert.Equal(LocalWhisperEngine.MissingModelText, lines[^1]);
        Assert.Empty(engine.Calls);

        refusal = null;
        Assert.True(await controller.StartAsync(DictationTarget.Cursor));
        Assert.Equal(["start"], engine.Calls);
        await controller.CancelAsync();
    }

    [Fact]
    public void The_pickers_say_windows_speech_and_local_whisper_and_keep_the_stored_values()
    {
        Assert.Equal("Windows Speech", DictationValues.Label(DictationValues.SystemSpeech, DictationValues.Engines));
        Assert.Equal("Local Whisper", DictationValues.Label(DictationValues.WhisperLocal, DictationValues.Engines));
        Assert.Equal("apple_speech", DictationValues.SystemSpeech);
        Assert.Equal("whisper_local", DictationValues.WhisperLocal);
        Assert.Equal("hybrid_whisper", DictationValues.HybridWhisper);
    }

    [Fact]
    public async Task Hybrid_engine_and_router_prefer_whisper_when_ready_and_fallback_cleanly()
    {
        var system = new FakeEngine { Transcript = "from system" };
        var local = new FakeEngine { Transcript = "from turbo" };
        var ready = false;
        var autoTriggered = 0;
        var hybrid = new HybridDictationEngine(system, local, () => ready, () => autoTriggered++);
        var router = new DictationEngineRouter(system, () => local, () => DictationValues.HybridWhisper, () => hybrid);

        Assert.True(await router.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Equal(1, autoTriggered);
        Assert.Equal("from system", await router.StopAsync());

        ready = true;
        Assert.True(await router.StartAsync(_ => { }, TestContext.Current.CancellationToken));
        Assert.Equal(1, autoTriggered);
        Assert.Equal("from turbo", await router.StopAsync());
    }

    private sealed class FakeRecorder : IWavRecorder
    {
        public bool Opens { get; init; } = true;
        public List<string> Calls { get; } = [];

        public Task<bool> StartAsync(string path, Action<double> level, CancellationToken ct = default)
        {
            Calls.Add("start");
            if (!Opens)
            {
                return Task.FromResult(false);
            }
            using (var file = File.Create(path))
            {
                WavFile.WriteHeader(file, 0);
                file.Write(new byte[640]);
                WavFile.Finish(file);
            }
            level(0.2);
            return Task.FromResult(true);
        }

        public Task StopAsync()
        {
            Calls.Add("stop");
            return Task.CompletedTask;
        }
    }

    private sealed class FakeRunner : IProcessRunner
    {
        public ProcessOutcome Outcome { get; init; } = new(0, "", false);
        public bool Throws { get; init; }
        public List<(string File, IReadOnlyList<string> Arguments, bool WavExisted)> Runs { get; } = [];

        public Task<ProcessOutcome> RunAsync(string file, IReadOnlyList<string> arguments, TimeSpan timeout, CancellationToken ct = default)
        {
            var wav = arguments[arguments.ToList().IndexOf("-f") + 1];
            Runs.Add((file, arguments, File.Exists(wav)));
            return Throws ? throw new System.ComponentModel.Win32Exception(2) : Task.FromResult(Outcome);
        }
    }
}
