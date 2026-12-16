using Flash.Kit.Actions;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Concise, human-readable family labels for rows in Settings → Commands so rows carry meaningful
/// category context ("System", "Window Management", "Clipboard", "AI", …) instead of repeating
/// "Built-in command" on every row.
/// </summary>
public static class CommandCategories
{
    private static readonly (string Prefix, string Label)[] _prefixes =
    [
        ("clipboard.", KindLabels.For(RecordKinds.Clip)),
        ("calendar.", "Calendar"),
        ("store.", "Plugins"),
        ("plugins.", "Plugins"),
        ("capture.", "Capture & Display"),
        ("screenshots.", "Capture & Display"),
        ("files.", "Files"),
        ("projects.", "Files"),
        ("obsidian.", "Notes & Tasks"),
        ("browsers.", "Web & Browsers"),
        ("browser.", "Web & Browsers"),
        ("web.", "Web & Browsers"),
        ("translate.", "Web & Browsers"),
        ("define.", "Web & Browsers"),
        ("timers.", "Timers & Focus"),
        ("notes.", "Notes & Tasks"),
        ("tasks.", "Notes & Tasks"),
        ("dev.", "Developer"),
        ("shell.", "Developer"),
        ("text.", "Developer"),
        ("security.", "Security"),
        ("network.", "Network & Devices"),
        ("net.", "Network & Devices"),
        ("wifi.", "Network & Devices"),
        ("bluetooth.", "Network & Devices"),
        ("system.", KindLabels.For(RecordKinds.SystemStat)),
        ("processes.", KindLabels.For(RecordKinds.SystemStat)),
        ("apps.", KindLabels.For(RecordKinds.SystemStat)),
        ("flash.", KindLabels.For(RecordKinds.SystemStat)),
        ("navigation.", "Window Management"),
        ("workspaces.", "Window Management"),
        ("windows.", "Window Management"),
        ("hyper.", "Window Management"),
        ("media.", "Media & Audio"),
        ("audio.", "Media & Audio"),
        ("color.", "Capture & Display"),
        ("emoji.", KindLabels.For(RecordKinds.Emoji)),
        ("snippets.", "Snippets"),
        ("quicklinks.", "Quicklinks"),
        ("dictation.", "Dictation"),
        ("ai.", "AI"),
        ("mcp.", "MCP Hub"),
        ("studio.", "Appearance"),
        ("migrator.", KindLabels.For(RecordKinds.SystemStat)),
        ("calculator.", KindLabels.For(RecordKinds.Calculator)),
    ];

    /// <summary>The concise family subtitle for <paramref name="itemKey"/> and <paramref name="source"/>.</summary>
    public static string For(string itemKey, CommandSource source)
    {
        var colon = itemKey.IndexOf(':', StringComparison.Ordinal);
        var plugin = colon < 0 ? "" : itemKey[..colon];
        var rest = colon < 0 ? itemKey : itemKey[(colon + 1)..];
        return plugin switch
        {
            "commands" => ForBuiltInKey(rest),
            "windows" => "Window Management",
            "calculator" or "calc_history" => KindLabels.For(RecordKinds.Calculator),
            "clipboard" => KindLabels.For(RecordKinds.Clip),
            "apps" => KindLabels.For(RecordKinds.App),
            "quicklinks" => "Quicklinks",
            "snippets" => "Snippets",
            "files" => "Files",
            "shell" => KindLabels.For(RecordKinds.Script),
            _ => source switch
            {
                CommandSource.Apps => KindLabels.For(RecordKinds.App),
                CommandSource.Plugins => KindLabels.For(RecordKinds.Plugin),
                CommandSource.Custom => "Custom",
                _ => "General",
            },
        };
    }

    private static string ForBuiltInKey(string key)
    {
        if (key is "tool.snap_zones" or "tool.visual_switcher" or "tool.focus_dim" or "tool.pin_overlay" or "tool.window_opacity")
        {
            return "Window Management";
        }
        if (key is "tool.screen_recorder" or "tool.screen_ocr" or "tool.screen_draw" or "tool.screen_ruler"
            or "tool.scroll_stitcher" or "tool.color_loupe" or "tool.frame_guide" or "tool.camera_mirror"
            or "tool.cursor_spotlight" or "tool.night_dim" or "tool.monitor_brightness" or "tool.display_hud")
        {
            return "Capture & Display";
        }
        if (key is "tool.audio_mixer" or "tool.ambient_noise" or "tool.mic_mute" or "tool.read_aloud" or "tool.voice_note" or "tool.video_tools")
        {
            return "Media & Audio";
        }
        if (key is "tool.floating_timer" or "tool.world_clock" or "tool.break_curtain" or "tool.quick_checklist" or "tool.teleprompter")
        {
            return "Timers & Focus";
        }
        if (key is "tool.file_peek" or "tool.file_shelf" or "tool.file_locksmith" or "tool.disk_hash" or "tool.dircompare_gitignore" or "tool.leftovers_certs")
        {
            return "Files";
        }
        if (key is "tool.hosts_env")
        {
            return "Developer";
        }
        if (key is "tool.bluetooth_hud")
        {
            return "Network & Devices";
        }
        if (key is "tool.auto_theme")
        {
            return "Appearance";
        }
        foreach (var (prefix, label) in _prefixes)
        {
            if (key.StartsWith(prefix, StringComparison.Ordinal))
            {
                return label;
            }
        }
        return key.StartsWith("tool.", StringComparison.Ordinal) ? "Utilities" : "System";
    }
}
