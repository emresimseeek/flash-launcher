using System.Runtime.InteropServices;
using Flash.Kit.Display;
using Windows.ApplicationModel.DataTransfer;
using Windows.Media.SpeechRecognition;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT <see cref="SpeechRecognizer"/> continuous dictation driver using Windows Speech Recognition
/// (online dictation). Releases the microphone immediately via <c>StopAsync()</c>/<c>CancelAsync()</c> +
/// <c>Dispose()</c> on stop, hide, Escape, or disposal. Zero hand-written P/Invoke and zero reflection.
/// </summary>
internal sealed partial class WinRtVoiceNoteDriver : IVoiceNoteDriver, IDisposable
{
    private const int HResultPrivacyPolicyDeclined = unchecked((int)0x80045509);
    private const int HResultNoCaptureDevices = unchecked((int)0x8004550A);

    private readonly SemaphoreSlim _gate = new(1, 1);
    private SpeechRecognizer? _recognizer;
    private Action<string>? _onHypothesis;
    private Action<string>? _onFinalized;
    private Action<bool>? _onCompleted;
    private bool _disposed;

    /// <inheritdoc />
    public async Task<VoiceNoteStartResult> StartListeningAsync(
        Action<string> onHypothesis,
        Action<string> onFinalized,
        Action<bool>? onCompleted = null,
        CancellationToken ct = default)
    {
        if (_disposed)
        {
            return VoiceNoteStartResult.Unavailable;
        }

        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            await StopLockedAsync().ConfigureAwait(false);

            SpeechRecognizer? recognizer = null;
            try
            {
                recognizer = new SpeechRecognizer();
                var constraint = new SpeechRecognitionTopicConstraint(
                    SpeechRecognitionScenario.Dictation,
                    "dictation");
                recognizer.Constraints.Add(constraint);

                var compile = await recognizer.CompileConstraintsAsync().AsTask(ct).ConfigureAwait(false);
                if (compile.Status != SpeechRecognitionResultStatus.Success)
                {
                    recognizer.Dispose();
                    return VoiceNoteStartResult.Unavailable;
                }

                _onHypothesis = onHypothesis;
                _onFinalized = onFinalized;
                _onCompleted = onCompleted;
                recognizer.HypothesisGenerated += OnHypothesisGenerated;
                recognizer.ContinuousRecognitionSession.ResultGenerated += OnResultGenerated;
                recognizer.ContinuousRecognitionSession.Completed += OnSessionCompleted;

                await recognizer.ContinuousRecognitionSession.StartAsync().AsTask(ct).ConfigureAwait(false);
                _recognizer = recognizer;
                return VoiceNoteStartResult.Started;
            }
            catch (UnauthorizedAccessException)
            {
                CleanupFailedRecognizer(recognizer);
                return VoiceNoteStartResult.PermissionDenied;
            }
            catch (COMException ex) when (ex.HResult == HResultPrivacyPolicyDeclined)
            {
                CleanupFailedRecognizer(recognizer);
                return VoiceNoteStartResult.PermissionDenied;
            }
            catch (COMException ex) when (ex.HResult == HResultNoCaptureDevices)
            {
                CleanupFailedRecognizer(recognizer);
                return VoiceNoteStartResult.Unavailable;
            }
            catch (OperationCanceledException)
            {
                CleanupFailedRecognizer(recognizer);
                throw;
            }
            catch
            {
                CleanupFailedRecognizer(recognizer);
                return VoiceNoteStartResult.Unavailable;
            }
        }
        finally
        {
            _gate.Release();
        }
    }

    /// <inheritdoc />
    public async Task StopListeningAsync()
    {
        if (_disposed)
        {
            return;
        }
        await _gate.WaitAsync().ConfigureAwait(false);
        try
        {
            await StopLockedAsync().ConfigureAwait(false);
        }
        finally
        {
            _gate.Release();
        }
    }

    /// <inheritdoc />
    public bool CopyTextToClipboard(string text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return false;
        }
        try
        {
            var pkg = new DataPackage();
            pkg.SetText(text);
            Clipboard.SetContent(pkg);
            Clipboard.Flush();
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public async Task<bool> WriteMarkdownFileAsync(string outputPath, string markdown, CancellationToken ct = default)
    {
        if (string.IsNullOrWhiteSpace(outputPath) || string.IsNullOrWhiteSpace(markdown))
        {
            return false;
        }
        try
        {
            var dir = Path.GetDirectoryName(outputPath);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var temp = string.Concat(outputPath, ".", Guid.NewGuid().ToString("N")[..8], ".tmp");
            await File.WriteAllTextAsync(temp, markdown, ct).ConfigureAwait(false);
            File.Move(temp, outputPath, overwrite: false);
            return true;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool OpenPrivacySettings()
    {
        try
        {
            _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:privacy-speech"));
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        try
        {
            StopLockedSync();
        }
        finally
        {
            _gate.Dispose();
        }
    }

    private void OnHypothesisGenerated(SpeechRecognizer sender, SpeechRecognitionHypothesisGeneratedEventArgs args)
    {
        if (!_disposed && args.Hypothesis?.Text is { } text)
        {
            _onHypothesis?.Invoke(text);
        }
    }

    private void OnResultGenerated(
        SpeechContinuousRecognitionSession sender,
        SpeechContinuousRecognitionResultGeneratedEventArgs args)
    {
        if (!_disposed && args.Result?.Text is { } text)
        {
            _onFinalized?.Invoke(text);
        }
    }

    private void OnSessionCompleted(
        SpeechContinuousRecognitionSession sender,
        SpeechContinuousRecognitionCompletedEventArgs args)
    {
        if (_disposed)
        {
            return;
        }
        var hadError = args.Status is not SpeechRecognitionResultStatus.Success
            and not SpeechRecognitionResultStatus.UserCanceled;
        _onCompleted?.Invoke(hadError);
    }

    private void CleanupFailedRecognizer(SpeechRecognizer? recognizer)
    {
        _onHypothesis = null;
        _onFinalized = null;
        _onCompleted = null;
        if (recognizer is null)
        {
            return;
        }
        try
        {
            recognizer.HypothesisGenerated -= OnHypothesisGenerated;
            recognizer.ContinuousRecognitionSession.ResultGenerated -= OnResultGenerated;
            recognizer.ContinuousRecognitionSession.Completed -= OnSessionCompleted;
            recognizer.Dispose();
        }
        catch
        {
            // Ignore cleanup errors.
        }
    }

    private async Task StopLockedAsync()
    {
        _onHypothesis = null;
        _onFinalized = null;
        _onCompleted = null;
        var recognizer = _recognizer;
        _recognizer = null;
        if (recognizer is null)
        {
            return;
        }

        try
        {
            recognizer.HypothesisGenerated -= OnHypothesisGenerated;
            recognizer.ContinuousRecognitionSession.ResultGenerated -= OnResultGenerated;
            recognizer.ContinuousRecognitionSession.Completed -= OnSessionCompleted;
            await recognizer.ContinuousRecognitionSession.StopAsync().AsTask().ConfigureAwait(false);
        }
        catch
        {
            try
            {
                await recognizer.ContinuousRecognitionSession.CancelAsync().AsTask().ConfigureAwait(false);
            }
            catch
            {
                // Ignore stop/cancel races.
            }
        }
        finally
        {
            recognizer.Dispose();
        }
    }

    private void StopLockedSync()
    {
        _onHypothesis = null;
        _onFinalized = null;
        _onCompleted = null;
        var recognizer = _recognizer;
        _recognizer = null;
        if (recognizer is null)
        {
            return;
        }

        try
        {
            recognizer.HypothesisGenerated -= OnHypothesisGenerated;
            recognizer.ContinuousRecognitionSession.ResultGenerated -= OnResultGenerated;
            recognizer.ContinuousRecognitionSession.Completed -= OnSessionCompleted;
            recognizer.ContinuousRecognitionSession.CancelAsync().AsTask().GetAwaiter().GetResult();
        }
        catch
        {
            // Ignore shutdown races.
        }
        finally
        {
            recognizer.Dispose();
        }
    }
}
