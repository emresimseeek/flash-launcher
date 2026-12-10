using System.Globalization;

namespace Flash.Kit.NowPlaying;

/// <summary>One read of the default output device: its volume and mute state, and its name.</summary>
/// <param name="Volume">The master volume from 0 to 1, or null when there is no output device or its volume
/// could not be read.</param>
/// <param name="IsMuted">Whether the output is muted.</param>
/// <param name="CanMute">Whether the output's mute state could be read, and so can be changed.</param>
/// <param name="DeviceName">The device's friendly name, or null when there is none or it could not be read.
/// User data: never logged.</param>
public sealed record MediaOutputRead(float? Volume, bool IsMuted, bool CanMute, string? DeviceName)
{
    /// <summary>The read when there is no output device at all.</summary>
    public static MediaOutputRead None { get; } = new(null, false, false, null);
}

/// <summary>The volume and mute state a change notice carries, so a burst of them needs no read.</summary>
/// <param name="Volume">The master volume from 0 to 1.</param>
/// <param name="IsMuted">Whether the output is muted.</param>
public readonly record struct MediaOutputLevel(float Volume, bool IsMuted);

/// <summary>
/// The system's default output device (the multimedia render endpoint). Reads and writes run on the calling
/// thread; <see cref="Changed"/> may be raised on any thread, and only while watched.
/// </summary>
public interface IMediaOutput
{
    /// <summary>Reads the default output device now.</summary>
    MediaOutputRead Read();

    /// <summary>Sets the master volume (0 to 1); false when the device refused or is gone.</summary>
    bool SetVolume(float level);

    /// <summary>Mutes or unmutes; false when the device refused or is gone.</summary>
    bool SetMuted(bool muted);

    /// <summary>Raised when another app or the system changed the volume or mute state, with the new level,
    /// or with null when the device itself changed (another default, or a new name) and must be read again.
    /// A change this driver made itself is not raised.</summary>
    event Action<MediaOutputLevel?>? Changed;

    /// <summary>Starts watching for changes.</summary>
    void StartWatching();

    /// <summary>Stops watching; nothing is held afterwards.</summary>
    void StopWatching();
}

/// <summary>The audio bar as it should look now.</summary>
/// <param name="Fraction">Where the volume bar stands, 0 to 1.</param>
/// <param name="CanSetVolume">Whether the volume bar takes a drag.</param>
/// <param name="Percent">The label beside the bar: the percentage, "Mute", or a dash when unknown.</param>
/// <param name="IsSilent">Whether the mute button shows the struck-out speaker: muted, silent or unknown.</param>
/// <param name="IsMuted">Whether the output is muted (the mute button reads as pressed).</param>
public sealed record MediaAudioBar(double Fraction, bool CanSetVolume, string Percent, bool IsSilent, bool IsMuted)
{
    /// <summary>The device line: its name, or the generic one when no name is known.</summary>
    public string Device { get; init; } = MediaOutputModel.SystemOutput;
}

/// <summary>
/// The Media Controller's volume, mute and output bar (UI thread). It follows the default output device while
/// the surface shows and writes the user's changes with the Mac's rules: a volume above zero unmutes, and a
/// failed write leaves a status line. Nothing is read or held while the surface is closed.
/// </summary>
public sealed class MediaOutputModel
{
    /// <summary>The device line when the device has no name, or there is none.</summary>
    public const string SystemOutput = "System Output";

    /// <summary>The label of a muted output.</summary>
    public const string MutedLabel = "Mute";

    /// <summary>The label when the volume is not known.</summary>
    public const string UnknownLabel = "—";

    /// <summary>The status line when the volume could not be changed.</summary>
    public const string NoVolumeText = "This output's volume can't be changed";

    /// <summary>The status line when the output has no mute control.</summary>
    public const string NoMuteText = "This output has no mute control";

    // The Mac's threshold: at or below it the speaker is struck out.
    private const float Silence = 0.001f;

    private readonly IMediaOutput _output;
    private readonly Func<Action, bool> _post;
    private MediaOutputRead _read = MediaOutputRead.None;
    private bool _isOpen;

    // Notices arrive on Core Audio's threads; the latest level, or the need for a full read, waits here for
    // one UI turn.
    private readonly Lock _noticeGate = new();
    private MediaOutputLevel? _pendingLevel;
    private bool _needsRead;
    private bool _isNoticePosted;

    // A drag writes at most once per UI turn, the latest fraction; a refusal ends its writes until release.
    private float? _pendingVolume;
    private bool _isWritePosted;
    private bool _wasDragRefused;
    private bool _hasDragUnmuted;

    /// <summary>Creates the model.</summary>
    /// <param name="output">The default output device.</param>
    /// <param name="post">Runs work on the UI thread; false once the app is quitting.</param>
    public MediaOutputModel(IMediaOutput output, Func<Action, bool> post)
    {
        ArgumentNullException.ThrowIfNull(output);
        ArgumentNullException.ThrowIfNull(post);
        _output = output;
        _post = post;
        output.Changed += OutputChanged;
    }

    /// <summary>Raised after the bar changed.</summary>
    public event Action? Changed;

    /// <summary>The bar now.</summary>
    public MediaAudioBar Bar => BarOf(_read);

    /// <summary>The surface opened: the device is read and watched.</summary>
    public void Open()
    {
        if (_isOpen)
        {
            return;
        }
        _isOpen = true;
        _output.StartWatching();
        Refresh();
    }

    /// <summary>The surface closed: the watch ends, a drag's unwritten level is dropped and nothing is held.</summary>
    public void Close()
    {
        if (!_isOpen)
        {
            return;
        }
        _isOpen = false;
        _output.StopWatching();
        ResetDrag();
    }

    /// <summary>Reads the device again; any notice still on its way is covered by this read.</summary>
    public void Refresh()
    {
        lock (_noticeGate)
        {
            _pendingLevel = null;
            _needsRead = false;
        }
        _read = _output.Read();
        Changed?.Invoke();
    }

    /// <summary>The volume bar was pressed or dragged to <paramref name="fraction"/> of full. The level is
    /// written on the next UI turn, the latest one only; above zero it also unmutes, once per drag, as the
    /// Mac's slider does.</summary>
    public void DragVolume(double fraction)
    {
        if (!_isOpen || _read.Volume is null || _wasDragRefused)
        {
            return;
        }
        _pendingVolume = (float)Math.Clamp(double.IsFinite(fraction) ? fraction : 0, 0, 1);
        if (_isWritePosted)
        {
            return;
        }
        _isWritePosted = _post(WritePending);
    }

    /// <summary>The drag let go: its last level is written now. After a refused write the device is read
    /// once, so the bar goes back to the real level. The status line on failure, else null.</summary>
    public string? EndVolumeDrag()
    {
        if (_pendingVolume is { } level && !_wasDragRefused)
        {
            _pendingVolume = null;
            Write(level);
        }
        var wasRefused = _wasDragRefused;
        ResetDrag();
        if (!wasRefused)
        {
            return null;
        }
        Refresh();
        return NoVolumeText;
    }

    /// <summary>Mutes an unmuted output and unmutes a muted one. The status line on failure, else null.</summary>
    public string? ToggleMute()
    {
        if (!_read.CanMute)
        {
            return NoMuteText;
        }
        var muted = !_read.IsMuted;
        if (!_output.SetMuted(muted))
        {
            Refresh();
            return NoMuteText;
        }
        _read = _read with { IsMuted = muted };
        Changed?.Invoke();
        return null;
    }

    /// <summary>The bar <paramref name="read"/> draws.</summary>
    public static MediaAudioBar BarOf(MediaOutputRead read)
    {
        ArgumentNullException.ThrowIfNull(read);
        var device = string.IsNullOrWhiteSpace(read.DeviceName) ? SystemOutput : read.DeviceName.Trim();
        if (read.Volume is not { } raw)
        {
            return new MediaAudioBar(0, false, UnknownLabel, true, read.IsMuted) { Device = device };
        }
        var volume = Math.Clamp((double)raw, 0, 1);
        var label = read.IsMuted ? MutedLabel : $"{Math.Round(volume * 100, MidpointRounding.AwayFromZero).ToString(CultureInfo.InvariantCulture)}%";
        return new MediaAudioBar(volume, true, label, IsSilentAt(volume, read.IsMuted), read.IsMuted) { Device = device };
    }

    /// <summary>Whether the speaker is struck out at <paramref name="volume"/>: muted or silent. Compared in
    /// single precision, as the device reports the level and the Mac compares it.</summary>
    public static bool IsSilentAt(double volume, bool isMuted) => isMuted || (float)volume <= Silence;

    private void WritePending()
    {
        _isWritePosted = false;
        if (_pendingVolume is not { } level || _wasDragRefused || !_isOpen)
        {
            return;
        }
        _pendingVolume = null;
        Write(level);
    }

    private void Write(float level)
    {
        if (!_output.SetVolume(level))
        {
            _wasDragRefused = true;
            _pendingVolume = null;
            return;
        }
        var muted = _read.IsMuted;
        if (level > 0 && muted && _read.CanMute && !_hasDragUnmuted)
        {
            _hasDragUnmuted = true;
            muted = !_output.SetMuted(false);
        }
        _read = _read with { Volume = level, IsMuted = muted };
        Changed?.Invoke();
    }

    // A posted write still on its way finds nothing pending and does nothing.
    private void ResetDrag()
    {
        _pendingVolume = null;
        _wasDragRefused = false;
        _hasDragUnmuted = false;
    }

    // A burst of notices (another app's slider being dragged) is drawn once per UI turn from the latest
    // level; only a device change reads the device.
    private void OutputChanged(MediaOutputLevel? level)
    {
        lock (_noticeGate)
        {
            if (level is { } known)
            {
                _pendingLevel = known;
            }
            else
            {
                _needsRead = true;
            }
            if (_isNoticePosted)
            {
                return;
            }
            _isNoticePosted = true;
        }
        if (!_post(ApplyNotice))
        {
            lock (_noticeGate)
            {
                _isNoticePosted = false;
            }
        }
    }

    private void ApplyNotice()
    {
        MediaOutputLevel? level;
        bool needsRead;
        lock (_noticeGate)
        {
            level = _pendingLevel;
            needsRead = _needsRead;
            _pendingLevel = null;
            _needsRead = false;
            _isNoticePosted = false;
        }
        if (!_isOpen || (level is null && !needsRead))
        {
            return;
        }
        // A device change wins over a level: that level may belong to the device that is gone.
        if (needsRead || level is not { } known || _read.Volume is null)
        {
            Refresh();
            return;
        }
        _read = _read with { Volume = known.Volume, IsMuted = known.IsMuted };
        Changed?.Invoke();
    }
}
