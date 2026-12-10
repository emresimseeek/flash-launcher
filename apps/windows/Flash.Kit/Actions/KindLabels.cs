namespace Flash.Kit.Actions;

/// <summary>The record kinds of a result row, frozen and append-only in the bridge.</summary>
public static class RecordKinds
{
    /// <summary>An application.</summary>
    public const ushort App = 0;
    /// <summary>A file.</summary>
    public const ushort File = 1;
    /// <summary>A command, Flash's own rows included.</summary>
    public const ushort Command = 2;
    /// <summary>A clipboard clip.</summary>
    public const ushort Clip = 3;
    /// <summary>A snippet.</summary>
    public const ushort Snippet = 4;
    /// <summary>A calculator answer.</summary>
    public const ushort Calculator = 5;
    /// <summary>A quicklink.</summary>
    public const ushort Quicklink = 6;
    /// <summary>A folder.</summary>
    public const ushort Folder = 7;
    /// <summary>A plugin entry row.</summary>
    public const ushort Plugin = 8;
    /// <summary>A plugin result row.</summary>
    public const ushort PluginItem = 9;
    /// <summary>A script command.</summary>
    public const ushort Script = 10;
    /// <summary>A system settings pane.</summary>
    public const ushort SettingsPane = 11;
    /// <summary>A shortcut.</summary>
    public const ushort AppleShortcut = 12;
    /// <summary>A running process.</summary>
    public const ushort Process = 13;
    /// <summary>An audio device.</summary>
    public const ushort AudioDevice = 14;
    /// <summary>A timer or pomodoro.</summary>
    public const ushort Timer = 15;
    /// <summary>A selected-text action.</summary>
    public const ushort TextAction = 16;
    /// <summary>A color conversion or picker row.</summary>
    public const ushort Color = 17;
    /// <summary>A generator row (UUID, password, random).</summary>
    public const ushort Generator = 18;
    /// <summary>An open window.</summary>
    public const ushort Window = 19;
    /// <summary>A menu bar item.</summary>
    public const ushort MenuItem = 20;
    /// <summary>A translate or dictionary lookup row.</summary>
    public const ushort Lookup = 21;
    /// <summary>An editor project.</summary>
    public const ushort Project = 22;
    /// <summary>An Obsidian note.</summary>
    public const ushort Note = 23;
    /// <summary>A shell output line.</summary>
    public const ushort OutputLine = 24;
    /// <summary>A package manager entry.</summary>
    public const ushort Package = 25;
    /// <summary>A password vault item.</summary>
    public const ushort PasswordItem = 26;
    /// <summary>A system monitor stat.</summary>
    public const ushort SystemStat = 27;
    /// <summary>An IP address row.</summary>
    public const ushort IpAddress = 28;
    /// <summary>A speed test result.</summary>
    public const ushort SpeedResult = 29;
    /// <summary>A Bluetooth device.</summary>
    public const ushort BluetoothDevice = 30;
    /// <summary>A Wi-Fi network.</summary>
    public const ushort WifiNetwork = 31;
    /// <summary>A plugin store entry.</summary>
    public const ushort StoreEntry = 32;
    /// <summary>A plugin store source file.</summary>
    public const ushort StoreFile = 33;
    /// <summary>A plugin store source line.</summary>
    public const ushort StoreLine = 34;
    /// <summary>A plugin store notice.</summary>
    public const ushort StoreNotice = 35;
    /// <summary>A file manager selection entry.</summary>
    public const ushort FileSelection = 36;
    /// <summary>A plugin template.</summary>
    public const ushort PluginTemplate = 37;
    /// <summary>A browser tab.</summary>
    public const ushort Tab = 38;
    /// <summary>A music track.</summary>
    public const ushort Track = 39;
    /// <summary>A visited web page.</summary>
    public const ushort WebPage = 40;
    /// <summary>A browser bookmark.</summary>
    public const ushort Bookmark = 41;
    /// <summary>A screenshot.</summary>
    public const ushort Screenshot = 42;
    /// <summary>A calendar event.</summary>
    public const ushort CalendarEvent = 43;
    /// <summary>A contact.</summary>
    public const ushort Contact = 44;
    /// <summary>A reminder.</summary>
    public const ushort Reminder = 45;
    /// <summary>An OS app note.</summary>
    public const ushort AppNote = 46;
    /// <summary>An emoji.</summary>
    public const ushort Emoji = 47;
    /// <summary>A !bang shortcut.</summary>
    public const ushort Bang = 48;
    /// <summary>A Flash Markdown note.</summary>
    public const ushort FlashNote = 49;
    /// <summary>A Flash task.</summary>
    public const ushort FlashTask = 50;
    /// <summary>A local Git repository.</summary>
    public const ushort GitRepo = 51;
    /// <summary>An SSH host.</summary>
    public const ushort SshHost = 52;
    /// <summary>A Cron or Regex tester row.</summary>
    public const ushort DevTester = 53;
}

/// <summary>
/// The label at a row's right edge, keyed by record kind only. A result row carries no label of its own,
/// and what a row does (its verbs, its actions and their shortcuts) comes from the core's action list, so
/// this is the app's only word per kind.
/// </summary>
public static class KindLabels
{
    private static readonly string[] _labels =
    [
        "Application",     // 0  App
        "File",            // 1  File
        "Command",         // 2  Command
        "Clipboard",       // 3  Clip
        "Snippet",         // 4  Snippet
        "Calculator",      // 5  Calculator
        "Quicklink",       // 6  Quicklink
        "Folder",          // 7  Folder
        "Plugin",          // 8  Plugin
        "",                // 9  PluginItem
        "Script Command",  // 10 Script
        "Settings",        // 11 SettingsPane
        "Shortcut",        // 12 AppleShortcut
        "Process",         // 13 Process
        "Audio Device",    // 14 AudioDevice
        "Timer",           // 15 Timer
        "Text",            // 16 TextAction
        "Color",           // 17 Color
        "Generator",       // 18 Generator
        "Window",          // 19 Window
        "Menu Item",       // 20 MenuItem
        "",                // 21 Lookup
        "Project",         // 22 Project
        "Note",            // 23 Note
        "",                // 24 OutputLine
        "Package",         // 25 Package
        "Password",        // 26 PasswordItem
        "System",          // 27 SystemStat
        "Network",         // 28 IpAddress
        "Speed Test",      // 29 SpeedResult
        "Bluetooth",       // 30 BluetoothDevice
        "Wi-Fi",           // 31 WifiNetwork
        "",                // 32 StoreEntry
        "",                // 33 StoreFile
        "",                // 34 StoreLine
        "",                // 35 StoreNotice
        "Selection",       // 36 FileSelection
        "",                // 37 PluginTemplate
        "Tab",             // 38 Tab
        "Track",           // 39 Track
        "Web Page",        // 40 WebPage
        "Bookmark",        // 41 Bookmark
        "Screenshot",      // 42 Screenshot
        "Event",           // 43 CalendarEvent
        "Contact",         // 44 Contact
        "Reminder",        // 45 Reminder
        "Note",            // 46 AppNote
        "Emoji",           // 47 Emoji
        "Shortcut",        // 48 Bang
        "Note",            // 49 FlashNote
        "Task",            // 50 FlashTask
        "Git Repository",  // 51 GitRepo
        "SSH Host",        // 52 SshHost
        "Dev Tester",      // 53 DevTester
    ];

    /// <summary>The label for a record kind; empty for a kind this app does not know.</summary>
    public static string For(ushort kind) => kind < _labels.Length ? _labels[kind] : "";
}
