//! Searchable launcher command definitions for native host tools (screen capture/drawing/ruler,
//! audio/display HUDs, floating utilities). Each command dispatches `Action::FlashCommand("<name>")`
//! so the embedding app opens the corresponding native surface without extra ABI surface.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

const OPEN_TOOL: &str = "Open Tool";
const TOGGLE_TOOL: &str = "Toggle";

pub(super) const TOOL_SCREEN_RECORDER: Command = grouped(
    "tool.screen_recorder",
    "Screen Recorder",
    &["Record Screen", "Video Recording", "GIF Recorder"],
    CommandAction::Flash("screen_recorder"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_SCREEN_RULER: Command = grouped(
    "tool.screen_ruler",
    "Screen Ruler",
    &["Pixel Ruler", "Measure Pixels", "Measure Screen"],
    CommandAction::Flash("screen_ruler"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_SCREEN_DRAW: Command = grouped(
    "tool.screen_draw",
    "Screen Draw",
    &["Annotate Screen", "Draw on Screen", "Whiteboard"],
    CommandAction::Flash("screen_draw"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_PIN_OVERLAY: Command = grouped(
    "tool.pin_overlay",
    "Pin Image to Screen",
    &["Pin Overlay", "Pin Clipboard Image", "Float Image"],
    CommandAction::Flash("pin_overlay"),
    "Pin Image",
    CommandGroup::HostTools,
);

pub(super) const TOOL_SCROLL_STITCHER: Command = grouped(
    "tool.scroll_stitcher",
    "Scroll Capture",
    &["Scroll Stitcher", "Scrolling Screenshot", "Long Screenshot"],
    CommandAction::Flash("scroll_stitcher"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_CAMERA_MIRROR: Command = grouped(
    "tool.camera_mirror",
    "Webcam Mirror",
    &["Mirror Camera", "Preview Camera", "Ring Light"],
    CommandAction::Flash("camera_mirror"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FILE_SHELF: Command = grouped(
    "tool.file_shelf",
    "File Shelf",
    &["Drop Shelf", "Floating Shelf", "Drag Shelf"],
    CommandAction::Flash("file_shelf"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_AUDIO_MIXER: Command = grouped(
    "tool.audio_mixer",
    "Audio Mixer",
    &["Volume Mixer", "Sound Mixer", "Audio Routing"],
    CommandAction::Flash("audio_mixer"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MONITOR_BRIGHTNESS: Command = grouped(
    "tool.monitor_brightness",
    "Monitor Brightness",
    &[
        "External Display Brightness",
        "DDC Brightness",
        "Display Brightness",
    ],
    CommandAction::Flash("monitor_brightness"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_NIGHT_DIM: Command = grouped(
    "tool.night_dim",
    "Night Warmth & Dim",
    &[
        "Warm Screen",
        "Blue Light Filter",
        "Extra Dim",
        "Screen Dimmer",
    ],
    CommandAction::Flash("night_dim"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_BLUETOOTH_HUD: Command = grouped(
    "tool.bluetooth_hud",
    "Bluetooth Battery HUD",
    &["Headset Battery HUD", "Bluetooth Batteries"],
    CommandAction::Flash("bluetooth_hud"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_BATTERY_HEALTH: Command = grouped(
    "tool.battery_health",
    "Battery Health",
    &[
        "Charge Limiter",
        "Battery Cycle Count",
        "Battery Diagnostics",
    ],
    CommandAction::Flash("battery_health"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_VIDEO_TOOLS: Command = grouped(
    "tool.video_tools",
    "Video Tools",
    &["Compress Video", "Extract Audio", "Video to GIF"],
    CommandAction::Flash("video_tools"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_CURSOR_SPOTLIGHT: Command = grouped(
    "tool.cursor_spotlight",
    "Cursor Spotlight",
    &["Mouse Highlighter", "Presentation Pointer"],
    CommandAction::Flash("cursor_spotlight"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_KEY_VISUALIZER: Command = grouped(
    "tool.key_visualizer",
    "Keystroke Visualizer",
    &["Keycaster", "Show Keystrokes", "Key Display"],
    CommandAction::Flash("key_visualizer"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_TELEPROMPTER: Command = grouped(
    "tool.teleprompter",
    "Teleprompter",
    &["Script Prompter", "Floating Teleprompter"],
    CommandAction::Flash("teleprompter"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_AMBIENT_NOISE: Command = grouped(
    "tool.ambient_noise",
    "Ambient Focus Noise",
    &["White Noise", "Rain Sound", "Brown Noise", "Focus Sounds"],
    CommandAction::Flash("ambient_noise"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_WORLD_CLOCK: Command = grouped(
    "tool.world_clock",
    "World Clock Strip",
    &["Time Zones Strip", "Floating Clocks"],
    CommandAction::Flash("world_clock"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_QUICK_CHECKLIST: Command = grouped(
    "tool.quick_checklist",
    "Quick Checklist",
    &["Floating Checklist", "Mini Todo"],
    CommandAction::Flash("quick_checklist"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_AUTO_THEME: Command = grouped(
    "tool.auto_theme",
    "Auto Theme Scheduler",
    &["Sunrise Sunset Theme", "Dark Mode Schedule"],
    CommandAction::Flash("auto_theme"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_VISUAL_SWITCHER: Command = grouped(
    "tool.visual_switcher",
    "Visual Window Switcher",
    &["Window Thumbnails", "App Switcher"],
    CommandAction::Flash("visual_switcher"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FILE_LOCKSMITH: Command = grouped(
    "tool.file_locksmith",
    "File Locksmith",
    &["What Is Locking File", "File Locks", "Open Handles"],
    CommandAction::Flash("file_locksmith"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MENUBAR_ORGANIZER_MAC: Command = grouped(
    "tool.menubar_organizer",
    "Menu Bar Organizer",
    &["Hide Menu Bar Icons", "Bartender", "Status Bar Organizer"],
    CommandAction::Flash("menubar_organizer"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MENUBAR_ORGANIZER_WIN: Command = grouped(
    "tool.menubar_organizer",
    "Tray Organizer",
    &[
        "System Tray Organizer",
        "Pin Quick Tools",
        "Menu Bar Organizer",
    ],
    CommandAction::Flash("menubar_organizer"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MENUBAR_MONITOR_MAC: Command = grouped(
    "tool.menubar_monitor",
    "Menu Bar System Monitor",
    &["Live CPU RAM Monitor", "Toolbar Monitor"],
    CommandAction::Flash("menubar_monitor"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MENUBAR_MONITOR_WIN: Command = grouped(
    "tool.menubar_monitor",
    "Tray System Monitor",
    &["Live CPU RAM Monitor", "Menu Bar System Monitor"],
    CommandAction::Flash("menubar_monitor"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_VOICE_NOTE: Command = grouped(
    "tool.voice_note",
    "Local Voice Note",
    &["Voice Dictation", "Speech to Text", "Transcribe Voice"],
    CommandAction::Flash("voice_note"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_READ_ALOUD: Command = grouped(
    "tool.read_aloud",
    "Read Aloud",
    &["Text to Speech", "Speak Selection", "TTS"],
    CommandAction::Flash("read_aloud"),
    "Read Aloud",
    CommandGroup::HostTools,
);

pub(super) const TOOL_SNAP_ZONES: Command = grouped(
    "tool.snap_zones",
    "Custom Snap Zones",
    &["Window Snap Grid", "FancyZones"],
    CommandAction::Flash("snap_zones"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FOCUS_DIM: Command = grouped(
    "tool.focus_dim",
    "Focus Dimmer",
    &["Dim Inactive Windows", "HazeOver"],
    CommandAction::Flash("focus_dim"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_BREAK_CURTAIN: Command = grouped(
    "tool.break_curtain",
    "Break Curtain",
    &["Eye Rest Break", "Calm Break", "20-20-20"],
    CommandAction::Flash("break_curtain"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FLOATING_TIMER: Command = grouped(
    "tool.floating_timer",
    "Floating Timer HUD",
    &["Countdown HUD", "Stopwatch HUD"],
    CommandAction::Flash("floating_timer"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_DISPLAY_INSPECTOR: Command = grouped(
    "tool.display_inspector",
    "Display Inspector",
    &["Monitor Specs", "Display Resolution", "Screen DPI"],
    CommandAction::Flash("display_inspector"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_MIC_MUTE: Command = grouped(
    "tool.mic_mute",
    "Toggle Microphone Mute",
    &["Mute Mic", "Mic Push to Talk"],
    CommandAction::Flash("mic_mute"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_COLOR_LOUPE: Command = grouped(
    "tool.color_loupe",
    "Color Loupe & Contrast Checker",
    &["Screen Loupe", "WCAG Contrast Checker", "Pixel Magnifier"],
    CommandAction::Flash("color_loupe"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_SCREEN_OCR: Command = grouped(
    "tool.screen_ocr",
    "Screen OCR",
    &[
        "Capture Text from Screen",
        "Copy Text from Screen",
        "Recognize Text",
    ],
    CommandAction::Flash("screen_ocr"),
    OPEN_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_GAME_MODE_GUARD: Command = grouped(
    "tool.game_mode_guard",
    "Toggle Game Mode Guard",
    &["Game Mode", "Fullscreen Guard", "Pause Hotkeys in Games"],
    CommandAction::Flash("game_mode_guard"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_SPACE_QUICK_LOOK: Command = grouped(
    "tool.space_quick_look",
    "Toggle Space Quick Look",
    &["Quick Look", "Space Preview", "Preview Files with Space"],
    CommandAction::Flash("space_quick_look"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FLASH_ISLAND: Command = grouped(
    "tool.flash_island",
    "Toggle Flash Island",
    &["Island", "Floating Pill", "Live Activities"],
    CommandAction::Flash("flash_island"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FLASH_TOP_BAR: Command = grouped(
    "tool.flash_top_bar",
    "Toggle Flash Top Bar",
    &["Top Bar", "Status Bar", "Menu Bar"],
    CommandAction::Flash("flash_top_bar"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);

pub(super) const TOOL_FLASH_DOCK: Command = grouped(
    "tool.flash_dock",
    "Toggle Flash Dock",
    &["Dock", "App Dock", "Taskbar"],
    CommandAction::Flash("flash_dock"),
    TOGGLE_TOOL,
    CommandGroup::HostTools,
);
