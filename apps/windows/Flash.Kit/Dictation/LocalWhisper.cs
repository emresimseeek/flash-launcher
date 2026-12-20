using System.Buffers.Binary;
using System.Diagnostics;
using System.Globalization;
using System.Text;
using Flash.Kit.Support;

namespace Flash.Kit.Dictation;

/// <summary>
/// The WAV container whisper.cpp reads: 16 kHz, mono, 16-bit PCM (its README converts every input with
/// <c>ffmpeg -ar 16000 -ac 1 -c:a pcm_s16le</c>). The header is written first with empty sizes and patched once
/// the recording ends.
/// </summary>
public static class WavFile
{
    /// <summary>Samples per second.</summary>
    public const int SampleRate = 16000;

    /// <summary>Channels.</summary>
    public const short Channels = 1;

    /// <summary>Bits per sample.</summary>
    public const short BitsPerSample = 16;

    /// <summary>Bytes of the canonical PCM header.</summary>
    public const int HeaderBytes = 44;

    /// <summary>Writes the header for <paramref name="dataBytes"/> bytes of samples at the stream's start.</summary>
    public static void WriteHeader(Stream stream, uint dataBytes)
    {
        ArgumentNullException.ThrowIfNull(stream);
        Span<byte> header = stackalloc byte[HeaderBytes];
        const short blockAlign = Channels * BitsPerSample / 8;
        Encoding.ASCII.GetBytes("RIFF", header);
        BinaryPrimitives.WriteUInt32LittleEndian(header[4..], 36 + dataBytes);
        Encoding.ASCII.GetBytes("WAVE", header[8..]);
        Encoding.ASCII.GetBytes("fmt ", header[12..]);
        BinaryPrimitives.WriteUInt32LittleEndian(header[16..], 16);
        BinaryPrimitives.WriteInt16LittleEndian(header[20..], 1);
        BinaryPrimitives.WriteInt16LittleEndian(header[22..], Channels);
        BinaryPrimitives.WriteInt32LittleEndian(header[24..], SampleRate);
        BinaryPrimitives.WriteInt32LittleEndian(header[28..], SampleRate * blockAlign);
        BinaryPrimitives.WriteInt16LittleEndian(header[32..], blockAlign);
        BinaryPrimitives.WriteInt16LittleEndian(header[34..], BitsPerSample);
        Encoding.ASCII.GetBytes("data", header[36..]);
        BinaryPrimitives.WriteUInt32LittleEndian(header[40..], dataBytes);
        stream.Position = 0;
        stream.Write(header);
    }

    /// <summary>Patches the sizes once every sample is written.</summary>
    public static void Finish(Stream stream)
    {
        ArgumentNullException.ThrowIfNull(stream);
        var data = (uint)Math.Max(0, stream.Length - HeaderBytes);
        WriteHeader(stream, data);
        stream.Position = stream.Length;
    }

    /// <summary>The peak of a block of 16-bit samples as 0 to 1, for the pill's level.</summary>
    public static double Level(ReadOnlySpan<byte> samples)
    {
        var peak = 0;
        for (var i = 0; i + 1 < samples.Length; i += 2)
        {
            var value = Math.Abs((int)BinaryPrimitives.ReadInt16LittleEndian(samples[i..]));
            peak = Math.Max(peak, value);
        }
        return Math.Min(1.0, peak / 32768.0);
    }
}

/// <summary>Records the microphone into a WAV file in <see cref="WavFile"/>'s format.</summary>
public interface IWavRecorder
{
    /// <summary>Starts recording to <paramref name="path"/>; false when no microphone could be opened.</summary>
    Task<bool> StartAsync(string path, Action<double> level, CancellationToken ct = default);

    /// <summary>Stops and closes the file (complete header).</summary>
    Task StopAsync();
}

/// <summary>What a finished program run gave back.</summary>
public sealed record ProcessOutcome(int ExitCode, string StandardOutput, bool TimedOut);

/// <summary>Runs a program with an argument list (never a shell); the tests use a fake.</summary>
public interface IProcessRunner
{
    /// <summary>Runs <paramref name="file"/> and waits up to <paramref name="timeout"/>, killing it and its children
    /// past that or on <paramref name="ct"/>.</summary>
    Task<ProcessOutcome> RunAsync(string file, IReadOnlyList<string> arguments, TimeSpan timeout, CancellationToken ct = default);
}

/// <summary>The real runner: no shell, no window, output read in memory and never logged.</summary>
public sealed class SystemProcessRunner : IProcessRunner
{
    /// <inheritdoc />
    public async Task<ProcessOutcome> RunAsync(string file, IReadOnlyList<string> arguments, TimeSpan timeout, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(arguments);
        var start = new ProcessStartInfo(file)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var argument in arguments)
        {
            start.ArgumentList.Add(argument);
        }
        using var process = Process.Start(start) ?? throw new InvalidOperationException("process did not start");
        var stdout = process.StandardOutput.ReadToEndAsync(CancellationToken.None);
        // The error stream is drained so a chatty run cannot fill its pipe and stall; its text is dropped.
        var stderr = process.StandardError.ReadToEndAsync(CancellationToken.None);
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(timeout);
        try
        {
            await process.WaitForExitAsync(limit.Token).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
            try
            {
                process.Kill(entireProcessTree: true);
            }
            catch (InvalidOperationException)
            {
                // It ended between the timeout and the kill.
            }
            await process.WaitForExitAsync(CancellationToken.None).ConfigureAwait(false);
            _ = await stderr.ConfigureAwait(false);
            _ = await stdout.ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            return new ProcessOutcome(-1, string.Empty, TimedOut: true);
        }
        _ = await stderr.ConfigureAwait(false);
        return new ProcessOutcome(process.ExitCode, await stdout.ConfigureAwait(false), TimedOut: false);
    }
}

/// <summary>Finds the whisper.cpp command-line program the user installed; Flash ships none and downloads none.</summary>
public static class WhisperBinary
{
    /// <summary>The program names whisper.cpp builds have used, newest first (<c>main.exe</c> is the old name).</summary>
    public static IReadOnlyList<string> Names { get; } = ["whisper-cli.exe", "main.exe"];

    /// <summary>The first program found in bundled app helpers, the model folder, its <c>bin</c> folder, or on
    /// <paramref name="pathVariable"/> (only <c>whisper-cli.exe</c> on PATH: a <c>main.exe</c> there could be anything).</summary>
    public static string? Find(string modelFolder, Func<string, bool> exists, string? pathVariable)
    {
        ArgumentNullException.ThrowIfNull(exists);
        var baseDir = AppContext.BaseDirectory;
        foreach (var folder in new[] { Path.Combine(baseDir, "helpers"), baseDir, modelFolder, Path.Combine(modelFolder, "bin") })
        {
            foreach (var name in Names)
            {
                var candidate = Path.Combine(folder, name);
                if (exists(candidate))
                {
                    return candidate;
                }
            }
        }
        foreach (var folder in (pathVariable ?? "").Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            try
            {
                var candidate = Path.Combine(folder, Names[0]);
                if (Path.IsPathFullyQualified(candidate) && exists(candidate))
                {
                    return candidate;
                }
            }
            catch (ArgumentException)
            {
                // A malformed PATH entry is skipped.
            }
        }
        return null;
    }

    /// <summary>Clips at or above this duration use the full audio context; shorter clips get a reduced safe one.</summary>
    public const double ReducedAudioContextMaxDuration = 25.0;

    /// <summary>whisper.cpp audio frames are 20 ms each (50 frames per second).</summary>
    public const double AudioFramesPerSecond = 50.0;

    /// <summary>Full whisper encoder audio context (30 s).</summary>
    public const int FullAudioContextFrames = 1500;

    /// <summary>The arguments for one transcription: the model, the file, language, optional prompt, with
    /// timestamps and progress lines off, greedy decoding (<c>-bs 1 -bo 1</c>), Flash Attention (<c>-fa</c>),
    /// and a safe dynamic <c>-ac</c> for clips shorter than 25 s so speech is never truncated.</summary>
    public static IReadOnlyList<string> Arguments(string model, string wav, string language, int threads, string? prompt = null, double durationSeconds = 0)
    {
        var args = new List<string>
        {
            "-m", model,
            "-f", wav,
            "-l", WhisperLanguage(language),
            "-t", Math.Clamp(threads, 1, 16).ToString(CultureInfo.InvariantCulture),
            "-nt",
            "-np",
            "-bs", "1",
            "-bo", "1",
            "-fa",
        };
        if (AudioContextFrames(durationSeconds) is { } frames)
        {
            args.Add("-ac");
            args.Add(frames.ToString(CultureInfo.InvariantCulture));
        }
        if (!string.IsNullOrWhiteSpace(prompt))
        {
            args.Add("--prompt");
            args.Add(prompt.Trim());
        }
        return args;
    }

    /// <summary>Safe dynamic audio context: 64-frame rounded window with +1.5 s margin; null (full 1500) for clips >= 25 s.</summary>
    public static int? AudioContextFrames(double durationSeconds)
    {
        if (!double.IsFinite(durationSeconds) || durationSeconds <= 0 || durationSeconds >= ReducedAudioContextMaxDuration)
        {
            return null;
        }
        var raw = Math.Ceiling(((durationSeconds + 1.5) * AudioFramesPerSecond) / 64.0) * 64.0;
        return (int)Math.Min(FullAudioContextFrames, Math.Max(128.0, raw));
    }

    /// <summary>Duration in seconds of a recorded 16 kHz mono 16-bit WAV file; 0 when unavailable.</summary>
    public static double AudioDurationSeconds(string wavPath)
    {
        try
        {
            var info = new FileInfo(wavPath);
            if (!info.Exists)
            {
                return 0;
            }
            var dataBytes = Math.Max(0, info.Length - WavFile.HeaderBytes);
            return dataBytes / 2.0 / SampleRateForDuration;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return 0;
        }
    }

    private const double SampleRateForDuration = 16000.0;

    /// <summary>whisper.cpp takes a two-letter code or <c>auto</c>, not a BCP-47 tag.</summary>
    public static string WhisperLanguage(string? language)
    {
        var normalized = DictationValues.NormalizeLanguage(language);
        if (normalized == "auto")
        {
            return "auto";
        }
        var dash = normalized.IndexOfAny(['-', '_']);
        return (dash > 0 ? normalized[..dash] : normalized).ToLowerInvariant();
    }

    /// <summary>The transcript from standard output: lines joined, whisper.cpp's non-speech markers removed.</summary>
    public static string Transcript(string? stdout)
    {
        if (string.IsNullOrWhiteSpace(stdout))
        {
            return string.Empty;
        }
        var parts = new List<string>();
        foreach (var raw in stdout.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0 || (line.StartsWith('[') && line.EndsWith(']')) || (line.StartsWith('(') && line.EndsWith(')')))
            {
                continue;
            }
            parts.Add(line);
        }
        return string.Join(' ', parts);
    }
}

/// <summary>What the local engine needs, found again at every start so an install shows up without a restart.</summary>
/// <param name="Binary">The whisper.cpp program, or null.</param>
/// <param name="Model">The model file, or null when it is not downloaded.</param>
/// <param name="Language">The dictation language setting.</param>
/// <param name="Prompt">Optional bilingual prompt string from the core.</param>
public sealed record WhisperSetup(string? Binary, string? Model, string Language, string? Prompt = null);

/// <summary>
/// Local Whisper dictation: the microphone is recorded into a temporary WAV file, whisper.cpp transcribes it as a
/// separate program with an argument list and a time limit, and the file is deleted as soon as the run ends, on
/// every path (success, failure, cancel, timeout). Audio and text never leave the PC; neither is logged.
/// </summary>
public sealed class LocalWhisperEngine(
    IWavRecorder recorder,
    IProcessRunner runner,
    Func<WhisperSetup> setup,
    Func<string> tempFolder,
    TimeSpan? timeout = null) : IDictationEngine
{
    /// <summary>The longest a transcription may run before it is stopped.</summary>
    public static readonly TimeSpan DefaultTimeout = TimeSpan.FromSeconds(90);

    /// <summary>Shown when whisper.cpp's program is missing.</summary>
    public const string MissingBinaryText = "Local Whisper needs whisper-cli.exe. Put it in the model folder (Settings › Dictation) or on PATH.";

    /// <summary>Shown when the model is not downloaded.</summary>
    public const string MissingModelText = "Local Whisper needs its model. Download it in Settings › Dictation.";

    private readonly TimeSpan _timeout = timeout ?? DefaultTimeout;
    private string? _wav;
    private WhisperSetup? _setup;

    /// <summary>Why the last start or stop failed, for the status line; never contains spoken text.</summary>
    public string? LastError { get; private set; }

    /// <summary>The temporary recording, while one exists (tests check it is gone).</summary>
    public string? RecordingPath => _wav;

    /// <inheritdoc />
    public async Task<bool> StartAsync(Action<double> level, CancellationToken ct = default)
    {
        LastError = null;
        var now = setup();
        if (now.Model is null)
        {
            LastError = MissingModelText;
            return false;
        }
        if (now.Binary is null)
        {
            LastError = MissingBinaryText;
            return false;
        }
        _setup = now;
        var folder = tempFolder();
        _ = Directory.CreateDirectory(folder);
        _wav = Path.Combine(folder, $"flash-dictation-{Guid.NewGuid():N}.wav");
        bool started;
        try
        {
            started = await recorder.StartAsync(_wav, level, ct).ConfigureAwait(true);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"local dictation recorder failed type={e.GetType().Name}");
            started = false;
        }
        if (!started)
        {
            DeleteRecording();
        }
        return started;
    }

    /// <inheritdoc />
    public async Task<string> StopAsync()
    {
        if (_wav is not { } wav || _setup is not { } now)
        {
            return string.Empty;
        }
        try
        {
            await recorder.StopAsync().ConfigureAwait(true);
            var durationSeconds = WhisperBinary.AudioDurationSeconds(wav);
            var outcome = await runner.RunAsync(
                now.Binary!,
                WhisperBinary.Arguments(now.Model!, wav, now.Language, Environment.ProcessorCount / 2, now.Prompt, durationSeconds),
                _timeout).ConfigureAwait(true);
            if (outcome.TimedOut)
            {
                LastError = "Local Whisper took too long and was stopped";
                AppLog.Warn("local dictation timed out");
                return string.Empty;
            }
            if (outcome.ExitCode != 0)
            {
                LastError = "Local Whisper could not transcribe the recording";
                AppLog.Warn($"local dictation failed exit={outcome.ExitCode}");
                return string.Empty;
            }
            var text = WhisperBinary.Transcript(outcome.StandardOutput);
            AppLog.Info($"local dictation done chars={text.Length}");
            return text;
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            LastError = "Local Whisper could not run";
            AppLog.Warn($"local dictation run failed type={e.GetType().Name}");
            return string.Empty;
        }
        finally
        {
            DeleteRecording();
        }
    }

    /// <inheritdoc />
    public async Task CancelAsync()
    {
        try
        {
            if (_wav is not null)
            {
                await recorder.StopAsync().ConfigureAwait(true);
            }
        }
        finally
        {
            DeleteRecording();
        }
    }

    private void DeleteRecording()
    {
        var wav = _wav;
        _wav = null;
        _setup = null;
        if (wav is null)
        {
            return;
        }
        try
        {
            File.Delete(wav);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"dictation recording not deleted type={e.GetType().Name}");
        }
    }
}

/// <summary>
/// Picks the engine the settings name at every start (Windows Speech, Smart Hybrid, or Local Whisper) and keeps stop
/// and cancel with the engine that started, so a settings change mid-recording cannot strand a recording.
/// </summary>
public sealed class DictationEngineRouter(
    IDictationEngine systemSpeech,
    Func<IDictationEngine> localWhisper,
    Func<string> engineSetting,
    Func<IDictationEngine>? hybridWhisper = null)
    : IDictationEngine
{
    private IDictationEngine? _active;

    /// <summary>The engine of the running recording, or null.</summary>
    public IDictationEngine? Active => _active;

    /// <inheritdoc />
    public async Task<bool> StartAsync(Action<double> level, CancellationToken ct = default)
    {
        var chosen = engineSetting();
        var engine = chosen == DictationValues.WhisperLocal
            ? localWhisper()
            : chosen == DictationValues.HybridWhisper && hybridWhisper is not null
                ? hybridWhisper()
                : systemSpeech;
        _active = engine;
        var started = await engine.StartAsync(level, ct).ConfigureAwait(true);
        if (!started)
        {
            _active = null;
        }
        return started;
    }

    /// <inheritdoc />
    public async Task<string> StopAsync()
    {
        var engine = _active;
        _active = null;
        return engine is null ? string.Empty : await engine.StopAsync().ConfigureAwait(true);
    }

    /// <inheritdoc />
    public async Task CancelAsync()
    {
        var engine = _active;
        _active = null;
        if (engine is not null)
        {
            await engine.CancelAsync().ConfigureAwait(true);
        }
    }
}
