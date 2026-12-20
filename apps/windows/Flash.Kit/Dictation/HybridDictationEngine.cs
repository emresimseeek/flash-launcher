namespace Flash.Kit.Dictation;

/// <summary>
/// Zero-touch hybrid engine on Windows: when bundled/installed <c>whisper-cli.exe</c> and a multilingual model
/// (preferring <c>turbo</c>) are ready, runs local Whisper with the core's bilingual prompt; otherwise immediately
/// uses Windows Speech (and triggers a silent single-flight Turbo download when enabled) so dictation never blocks.
/// </summary>
public sealed class HybridDictationEngine(
    IDictationEngine systemSpeech,
    IDictationEngine localWhisper,
    Func<bool> whisperReady,
    Action? triggerAutoDownload = null) : IDictationEngine
{
    private IDictationEngine? _active;

    /// <inheritdoc />
    public async Task<bool> StartAsync(Action<double> level, CancellationToken ct = default)
    {
        if (whisperReady())
        {
            _active = localWhisper;
            if (await localWhisper.StartAsync(level, ct).ConfigureAwait(true))
            {
                return true;
            }
        }
        else
        {
            triggerAutoDownload?.Invoke();
        }
        _active = systemSpeech;
        var started = await systemSpeech.StartAsync(level, ct).ConfigureAwait(true);
        if (!started)
        {
            _active = null;
        }
        return started;
    }

    /// <inheritdoc />
    public async Task<string> StopAsync()
    {
        var active = _active;
        _active = null;
        if (active is null)
        {
            return string.Empty;
        }
        return await active.StopAsync().ConfigureAwait(true);
    }

    /// <inheritdoc />
    public async Task CancelAsync()
    {
        var active = _active;
        _active = null;
        if (active is not null)
        {
            await active.CancelAsync().ConfigureAwait(true);
        }
    }
}
