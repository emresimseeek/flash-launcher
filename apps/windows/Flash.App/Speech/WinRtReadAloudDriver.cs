using Flash.Kit.Speech;
using Flash.Kit.Support;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Media.SpeechSynthesis;

namespace Flash.App.Speech;

/// <summary>100% offline NativeAOT-compatible Windows WinRT speech synthesis and playback driver.</summary>
internal sealed partial class WinRtReadAloudDriver : IReadAloudDriver
{
    // Synthesis is a long await: a Stop or a newer call during it makes this ticket stale, and the
    // finished stream is then dropped instead of played.
    private readonly LatestRequest _request = new();
    private SpeechSynthesizer? _synthesizer;
    private MediaPlayer? _player;
    private MediaSource? _currentSource;
    private SpeechSynthesisStream? _currentStream;
    private Action? _onCompleted;
    private bool _disposed;

    /// <inheritdoc />
    public async Task<bool> SpeakAsync(string text, double rate, Action onCompleted)
    {
        if (_disposed || string.IsNullOrWhiteSpace(text))
        {
            return false;
        }
        Stop();
        var ticket = _request.Begin();
        SpeechSynthesisStream? stream = null;
        MediaSource? source = null;
        try
        {
            _synthesizer ??= new SpeechSynthesizer();
            _synthesizer.Options.SpeakingRate = Math.Clamp(rate, ReadAloudMetrics.MinRate, ReadAloudMetrics.MaxRate);

            stream = await _synthesizer.SynthesizeTextToStreamAsync(text);
            if (_disposed || !_request.IsCurrent(ticket))
            {
                stream.Dispose();
                return false;
            }

            EnsurePlayer();
            source = MediaSource.CreateFromStream(stream, stream.ContentType);
            _currentStream = stream;
            _currentSource = source;
            _onCompleted = onCompleted;
            _player!.Source = source;
            _player.Play();
            return true;
        }
        catch (Exception)
        {
            // What this call made but never handed to the player is released here; what it did hand over
            // goes through Stop, which a newer call must not get, since it owns the player by then.
            var ownSource = ReferenceEquals(source, _currentSource) ? null : source;
            var ownStream = ReferenceEquals(stream, _currentStream) ? null : stream;
            if (_request.IsCurrent(ticket))
            {
                Stop();
            }
            ownSource?.Dispose();
            ownStream?.Dispose();
            return false;
        }
    }

    /// <inheritdoc />
    public void Pause()
    {
        try
        {
            _player?.Pause();
        }
        catch (Exception)
        {
            // Ignore transient playback pause failures.
        }
    }

    /// <inheritdoc />
    public void Resume()
    {
        try
        {
            _player?.Play();
        }
        catch (Exception)
        {
            // Ignore transient playback resume failures.
        }
    }

    /// <inheritdoc />
    public void Stop()
    {
        _request.Cancel();
        _onCompleted = null;
        try
        {
            if (_player is not null)
            {
                _player.Pause();
                _player.Source = null;
            }
        }
        catch (Exception)
        {
            // Ignore playback teardown errors.
        }

        _currentSource?.Dispose();
        _currentSource = null;
        _currentStream?.Dispose();
        _currentStream = null;
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        Stop();
        _player?.Dispose();
        _player = null;
        _synthesizer?.Dispose();
        _synthesizer = null;
    }

    private void EnsurePlayer()
    {
        if (_player is not null)
        {
            return;
        }
        _player = new MediaPlayer();
        _player.MediaEnded += (_, _) => NotifyEnded();
        _player.MediaFailed += (_, _) => NotifyEnded();
    }

    private void NotifyEnded()
    {
        var cb = Interlocked.Exchange(ref _onCompleted, null);
        cb?.Invoke();
    }
}
