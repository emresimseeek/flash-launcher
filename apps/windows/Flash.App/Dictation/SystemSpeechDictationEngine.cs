using System.Text;
using Flash.App.Display;
using Flash.Kit.Dictation;
using Flash.Kit.Display;
using Microsoft.UI.Dispatching;

namespace Flash.App.Dictation;

/// <summary>
/// The System Speech engine: the Windows speech recognizer's continuous dictation, through the same driver the
/// voice note uses. Windows decides whether its dictation runs on the device or online (Settings › Privacy ›
/// Speech); Flash sends nothing anywhere itself. The level moves with recognized speech, since the recognizer
/// gives no audio level. Every callback is moved to the UI thread; the text is kept in memory only.
/// </summary>
internal sealed partial class SystemSpeechDictationEngine(DispatcherQueue queue) : IDictationEngine, IDisposable
{
    private readonly WinRtVoiceNoteDriver _driver = new();
    private readonly Lock _gate = new();
    private readonly StringBuilder _text = new();
    private string _pending = "";
    private Action<double>? _level;

    /// <summary>Raised on the UI thread with the live partial transcript while listening (never logged).</summary>
    public event Action<string>? PartialTranscriptChanged;

    /// <inheritdoc />
    public async Task<bool> StartAsync(Action<double> level, CancellationToken ct = default)
    {
        lock (_gate)
        {
            _text.Clear();
            _pending = "";
        }
        _level = level;
        var result = await _driver.StartListeningAsync(OnHypothesis, OnFinal, null, ct).ConfigureAwait(true);
        return result == VoiceNoteStartResult.Started;
    }

    /// <inheritdoc />
    public async Task<string> StopAsync()
    {
        await _driver.StopListeningAsync().ConfigureAwait(true);
        _level = null;
        lock (_gate)
        {
            // A phrase still being recognized when the user stopped is kept as last heard.
            if (_pending.Length > 0)
            {
                _ = _text.Append(_pending).Append(' ');
                _pending = "";
            }
            return _text.ToString().Trim();
        }
    }

    /// <inheritdoc />
    public async Task CancelAsync()
    {
        _level = null;
        await _driver.StopListeningAsync().ConfigureAwait(true);
        lock (_gate)
        {
            _text.Clear();
            _pending = "";
        }
    }

    public void Dispose() => _driver.Dispose();

    private void OnHypothesis(string text)
    {
        string combined;
        lock (_gate)
        {
            _pending = text;
            combined = (_text.ToString() + _pending).Trim();
        }
        ReportPartial(combined);
        Level(1.0);
    }

    private void OnFinal(string text)
    {
        string combined;
        lock (_gate)
        {
            _ = _text.Append(text).Append(' ');
            _pending = "";
            combined = _text.ToString().Trim();
        }
        ReportPartial(combined);
        Level(0.35);
    }

    private void ReportPartial(string text)
    {
        if (PartialTranscriptChanged is { } handler)
        {
            _ = queue.TryEnqueue(() => handler(text));
        }
    }

    private void Level(double value)
    {
        if (_level is { } report)
        {
            _ = queue.TryEnqueue(() => report(value));
        }
    }
}
