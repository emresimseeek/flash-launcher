namespace Flash.Kit.Actions;

/// <summary>Win32 virtual-key codes for media and volume system commands.</summary>
public static class MediaKeyCodes
{
    /// <summary>VK_VOLUME_MUTE (0xAD).</summary>
    public const ushort VolumeMute = 0xAD;
    /// <summary>VK_VOLUME_DOWN (0xAE).</summary>
    public const ushort VolumeDown = 0xAE;
    /// <summary>VK_VOLUME_UP (0xAF).</summary>
    public const ushort VolumeUp = 0xAF;
    /// <summary>VK_MEDIA_NEXT_TRACK (0xB0).</summary>
    public const ushort MediaNextTrack = 0xB0;
    /// <summary>VK_MEDIA_PREV_TRACK (0xB1).</summary>
    public const ushort MediaPreviousTrack = 0xB1;
    /// <summary>VK_MEDIA_PLAY_PAUSE (0xB3).</summary>
    public const ushort MediaPlayPause = 0xB3;

    /// <summary>Maps a Flash system command name to its Win32 virtual-key code.</summary>
    public static bool TryGet(string name, out ushort virtualKey)
    {
        virtualKey = name switch
        {
            "toggle_mute" => VolumeMute,
            "volume_down" => VolumeDown,
            "volume_up" => VolumeUp,
            "next_track" => MediaNextTrack,
            "previous_track" => MediaPreviousTrack,
            "play_pause" => MediaPlayPause,
            _ => 0,
        };
        return virtualKey != 0;
    }
}
