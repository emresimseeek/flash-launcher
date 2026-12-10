using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Where a search looks; same numbers as <c>FlashScope</c>.</summary>
public enum SearchScope : uint
{
    /// <summary>The root list.</summary>
    Root = 0,
    /// <summary>Clipboard history; the app opens it for a <c>ShowList("clipboard")</c> action.</summary>
    Clipboard = 1,
    /// <summary>Files and folders only, up to 50 rows.</summary>
    Files = 2,
    /// <summary>One installed plugin's rows; the <c>plugin</c> argument of <see cref="Core.Search"/> names it.</summary>
    Plugin = 3,
    /// <summary>Running processes and listening TCP ports.</summary>
    Processes = 4,
    /// <summary>Audio output devices.</summary>
    AudioOutput = 5,
    /// <summary>Audio input devices.</summary>
    AudioInput = 6,
    /// <summary>Running and paused timers, pomodoro, and keep awake.</summary>
    Timers = 7,
    /// <summary>Actions on the held text input; the query filters them by title.</summary>
    Text = 8,
    /// <summary>Open windows of running apps.</summary>
    OpenWindows = 9,
    /// <summary>Menu bar items of the frontmost app.</summary>
    MenuItems = 10,
    /// <summary>Text translation scope.</summary>
    Translate = 11,
    /// <summary>System dictionary definition scope.</summary>
    Define = 12,
    /// <summary>Calculator history entries.</summary>
    Calculator = 13,
    /// <summary>Recent projects of installed editors.</summary>
    Projects = 14,
    /// <summary>Obsidian vaults, daily notes, and notes.</summary>
    Obsidian = 15,
    /// <summary>Live shell output scope.</summary>
    Output = 16,
    /// <summary>OS package manager catalog scope.</summary>
    Packages = 17,
    /// <summary>1Password items.</summary>
    OnePassword = 18,
    /// <summary>Bitwarden items.</summary>
    Bitwarden = 19,
    /// <summary>Snippets scope with optional tag filter.</summary>
    Snippets = 20,
    /// <summary>Quicklinks scope with optional tag filter.</summary>
    Quicklinks = 21,
    /// <summary>Live System Monitor scope.</summary>
    Monitor = 22,
    /// <summary>Local IP Addresses scope.</summary>
    IpAddresses = 23,
    /// <summary>macOS Speed Test scope.</summary>
    SpeedTest = 24,
    /// <summary>Paired Bluetooth Devices scope.</summary>
    Bluetooth = 25,
    /// <summary>Wi-Fi networks scope.</summary>
    Wifi = 26,
    /// <summary>In-app plugin store entries.</summary>
    Store = 27,
    /// <summary>Source files of a store plugin.</summary>
    StoreSource = 28,
    /// <summary>Publish draft findings or author submissions.</summary>
    StorePublish = 29,
    /// <summary>Top list page of the plugin named in the request.</summary>
    PluginPage = 30,
    /// <summary>Selected items (or current folder) of the frontmost file manager.</summary>
    FileSelection = 31,
    /// <summary>Built-in plugin templates for Create Plugin.</summary>
    PluginTemplates = 32,
    /// <summary>Active tab of the frontmost browser.</summary>
    FrontTab = 33,
    /// <summary>Playing or paused tracks in supported music apps.</summary>
    NowPlaying = 34,
    /// <summary>Browser history pages across installed browsers.</summary>
    BrowserHistory = 35,
    /// <summary>Browser bookmarks across installed browsers.</summary>
    Bookmarks = 36,
    /// <summary>Pages visited in Flash's web panel.</summary>
    WebHistory = 37,
    /// <summary>Live tabs across running browsers.</summary>
    BrowserTabs = 38,
    /// <summary>Screenshots in configured or system screenshot folders.</summary>
    Screenshots = 39,
    /// <summary>Upcoming calendar events in My Schedule.</summary>
    Calendar = 40,
    /// <summary>macOS Contacts emails and phone numbers.</summary>
    Contacts = 41,
    /// <summary>macOS Reminders open/session-completed items and Add Reminder tail.</summary>
    Reminders = 42,
    /// <summary>Dedicated Add Reminder scope.</summary>
    ReminderAdd = 43,
    /// <summary>OS notes search scope.</summary>
    AppNotes = 44,
    /// <summary>Dedicated Create Note scope.</summary>
    AppNoteCreate = 45,
    /// <summary>Static Unicode emoji search scope.</summary>
    Emoji = 46,
    /// <summary>Indexed Downloads folder files sorted newest first.</summary>
    Downloads = 47,

    /// <summary>Recently modified indexed non-system files sorted newest first.</summary>
    RecentFiles = 48,
    /// <summary>First-party local Markdown notes scope.</summary>
    FlashNotes = 49,
    /// <summary>First-party local Flash tasks scope.</summary>
    FlashTasks = 50,
    /// <summary>In-RAM hierarchical folder navigator.</summary>
    FolderBrowse = 51,
    /// <summary>In-RAM largest and oldest file finder.</summary>
    LargeFiles = 52,
    /// <summary>Indexed local Git repositories with lazy branch resolution.</summary>
    GitRepos = 53,
    /// <summary>Parsed SSH hosts from ~/.ssh/config.</summary>
    SshHosts = 54,
    /// <summary>Offline Cron explainer and linear-time Regex tester.</summary>
    DevTester = 55,
    /// <summary>RAM-only multi-file buffer and bulk file actions.</summary>
    FileBuffer = 56,
    /// <summary>Live-preview batch renamer with atomic two-phase rename and undo.</summary>
    BatchRename = 57,
    /// <summary>Local Docker container control.</summary>
    Docker = 58,
    /// <summary>RAM-only FIFO / LIFO paste stack.</summary>
    PasteStack = 59,
    /// <summary>Persistent workspace scenes launcher.</summary>
    Workspaces = 60,
    /// <summary>Frontmost app keyboard shortcut cheatsheet.</summary>
    ShortcutCheatsheet = 61,
    /// <summary>Offline 2FA / TOTP generator and verification code extractor.</summary>
    Otp = 62,
    /// <summary>Pinned floating documentation and web URLs.</summary>
    FloatingWebDocs = 63,
    /// <summary>Hyper Key chord-to-target mappings.</summary>
    HyperKey = 64,
    /// <summary>Fast Image Tools (resize, compress, convert, remove background).</summary>
    ImageTools = 65,
    /// <summary>Disk Space Map and Dev Cache Hunter.</summary>
    DiskCacheHunter = 66,
    /// <summary>File Integrity and Hash Verifier (SHA-256 and BLAKE3).</summary>
    FileHash = 67,
    /// <summary>Rule-based folder automation (Mini Hazel).</summary>
    FolderRules = 68,
    /// <summary>One-click PIN-protected local LAN file share.</summary>
    LanDrop = 69,
    /// <summary>Hosts and local DNS profiles inspector.</summary>
    HostsProfiles = 70,
    /// <summary>Environment variables and PATH inspector.</summary>
    EnvManager = 71,
    /// <summary>Duplicate File and Photo Finder.</summary>
    DuplicateFinder = 72,
    /// <summary>One-Click Desktop Tidy with dry-run preview and undo.</summary>
    DesktopTidy = 73,
    /// <summary>Startup and Background Services Inspector.</summary>
    StartupServices = 74,
    /// <summary>Universal Archive Inspector and Safe Extractor.</summary>
    ArchiveInspector = 75,
    /// <summary>App Leftover and Data Inspector.</summary>
    AppLeftovers = 76,
    /// <summary>Local X.509 PEM/DER Certificate Inspector.</summary>
    CertInspector = 77,
    /// <summary>Project Folder Template Scaffolder.</summary>
    FolderTemplates = 78,
    /// <summary>Offline Password Strength and Entropy Auditor.</summary>
    PasswordAudit = 79,
    /// <summary>Folder Diff and BLAKE3 Content Compare.</summary>
    DirCompare = 80,
    /// <summary>Composable Offline .gitignore Generator and Matcher.</summary>
    GitignoreGen = 81,
    /// <summary>Offline Markdown Table, TOC, and Link Formatter.</summary>
    MarkdownTools = 82,
    /// <summary>Offline IPv4 and IPv6 CIDR Subnet Calculator.</summary>
    SubnetCalc = 83,
    /// <summary>Offline .env Diff and Template Validator.</summary>
    EnvDiff = 84,
    /// <summary>Offline HTTP/cURL and Query-String Inspector.</summary>
    HttpInspector = 85,
}

/// <summary>App-supplied project source for <see cref="Core.ProjectsSupply"/>; same numbers as <c>FlashProjectSource</c>.</summary>
public enum ProjectSource : uint
{
    /// <summary>Xcode recent projects supplied by the macOS app.</summary>
    Xcode = 1,
}

/// <summary>App-supplied bookmark source for <see cref="Core.BookmarksSupply"/>; same numbers as <c>FlashBookmarkSource</c>.</summary>
public enum BookmarkSource : uint
{
    /// <summary>Safari bookmarks and Reading List supplied by the macOS app.</summary>
    Safari = 1,
}

/// <summary>One bookmark supplied to <see cref="Core.BookmarksSupply"/>.</summary>
public sealed record BookmarkRecord(string Id, string Title, string Url, string Folder);

/// <summary>One screenshot record supplied to <see cref="Core.SetScreenshots"/> and <see cref="Core.ScreenshotsLatest"/>.</summary>
public sealed record ScreenshotRecord(long CreatedMs, ulong SizeBytes, string Path);

/// <summary>How a row was picked; same numbers as <c>FlashPick</c>.</summary>
public enum Pick : uint
{
    /// <summary>The main action.</summary>
    Primary = 0,
    /// <summary>The alternate action.</summary>
    Alternate = 1,
    /// <summary>The third action of a plugin row; every other row refuses it with InvalidArgument.</summary>
    Action3 = 2,
    /// <summary>The fourth action of a plugin row.</summary>
    Action4 = 3,
    /// <summary>The fifth action of a plugin row.</summary>
    Action5 = 4,
    /// <summary>The sixth action of a plugin row.</summary>
    Action6 = 5,
    /// <summary>The seventh action of a plugin row.</summary>
    Action7 = 6,
    /// <summary>The eighth action of a plugin row.</summary>
    Action8 = 7,
    /// <summary>A text clip pasted without its rich formats.</summary>
    PlainText = 8,
    /// <summary>A password row's username, answered with <see cref="FlashActionKind.CopyText"/>.</summary>
    Username = 9,
    /// <summary>Paste a text clip's RTF representation.</summary>
    PasteRtf = 10,
    /// <summary>Paste a text clip's HTML representation.</summary>
    PasteHtml = 11,
    /// <summary>Paste a text clip's HTML source as plain text.</summary>
    PasteHtmlSource = 12,
    /// <summary>Paste a file-list clip's paths as plain text.</summary>
    PastePaths = 13,
    /// <summary>Copy the text read from this image clip or screenshot row.</summary>
    ImageText = 14,
}

/// <summary>Bitmask narrowing <see cref="SearchScope.Clipboard"/> queries; 0 means every kind.</summary>
[Flags]
public enum ClipKinds : uint
{
    /// <summary>Every clip kind.</summary>
    All = 0,
    /// <summary>Plain text clips.</summary>
    Text = NativeMethods.FLASH_CLIP_KINDS_TEXT,
    /// <summary>Image clips.</summary>
    Image = NativeMethods.FLASH_CLIP_KINDS_IMAGE,
    /// <summary>File-list clips.</summary>
    Files = NativeMethods.FLASH_CLIP_KINDS_FILES,
}

/// <summary>Kinds of <see cref="FlashAction"/>; same numbers as the native <c>FlashActionKind</c>.</summary>
public enum FlashActionKind : uint
{
    /// <summary>Nothing to do.</summary>
    None = 0,
    /// <summary>Open an application by its launch value.</summary>
    OpenApp = 1,
    /// <summary>Open a file by path.</summary>
    OpenFile = 2,
    /// <summary>Open a URL.</summary>
    OpenUrl = 3,
    /// <summary>Copy the text to the clipboard.</summary>
    CopyText = 4,
    /// <summary>Paste the text into the frontmost app.</summary>
    PasteText = 5,
    /// <summary>Run a named system command.</summary>
    System = 6,
    /// <summary>Show a named sub-list inside flash.</summary>
    ShowList = 7,
    /// <summary>Paste the clip with this id in all its formats; read it with <see cref="Core.Clip(string)"/>.</summary>
    PasteClip = 8,
    /// <summary>Paste a calculator result into the frontmost app: the copied form, never the grouped title.</summary>
    PasteCalcResult = 9,
    /// <summary>Show this absolute path selected in Explorer; do not open it.</summary>
    RevealFile = 10,
    /// <summary>Run one of flash's own commands by name (<c>settings</c>, <c>whats_new</c>, <c>quit</c>,
    /// <c>reload_apps</c>); an unknown name is ignored.</summary>
    FlashCommand = 11,
    /// <summary>Copy the clip with this id in all its formats, without pasting; read it with
    /// <see cref="Core.Clip(string)"/>.</summary>
    CopyClip = 12,
    /// <summary>Open the sub-list named before the first LF of the argument (<c>files</c>, <c>clipboard</c>) with
    /// its field holding the text after the LF (may be empty), and search it; the panel stays. Only cores created
    /// with fallbacks on make it.</summary>
    SearchList = 13,
    /// <summary>Open the scope of the installed plugin named before the first LF of the argument, with its field
    /// holding the text after the LF (may be empty), and search it with <see cref="SearchScope.Plugin"/>; the panel
    /// stays.</summary>
    OpenPlugin = 14,
    /// <summary>Replace the field's text with the argument in the current scope and search it; the panel stays.</summary>
    SetQuery = 15,
    /// <summary>The plugin performs it: keep the panel and do nothing else. A <see cref="PluginActionEvent"/> may
    /// follow; no block of its own does.</summary>
    Pending = 16,
    /// <summary>Show one line in the panel's status line while the panel stays; arrives only in
    /// <see cref="PluginActionEvent"/>.</summary>
    ShowMessage = 17,
    /// <summary>Copy an image file to the clipboard; argument is <c>&lt;kind&gt;\n&lt;path&gt;</c>.</summary>
    CopyImage = 18,
    /// <summary>Copy the file at argument (an absolute path) to the clipboard as a file reference.</summary>
    CopyFile = 19,
    /// <summary>Paste only the plain text of the clip with this id; HTML and RTF are left out.</summary>
    PasteClipPlain = 20,
    /// <summary>Run a core-managed program for item key <c>arg</c> through <c>RunProgram</c>.</summary>
    RunProgram = 21,
    /// <summary>Ask the process identified by <c>&lt;pid&gt;.&lt;start_us&gt;</c> to quit cleanly.</summary>
    QuitProcess = 22,
    /// <summary>Force-quit the process identified by <c>&lt;pid&gt;.&lt;start_us&gt;</c> at once.</summary>
    ForceQuitProcess = 23,
    /// <summary>Set the default audio device; argument is <c>output</c> or <c>input</c>, LF, then device UID.</summary>
    SetAudioDevice = 24,
    /// <summary>Timer, pomodoro, or keep-awake state changed; reconcile from <see cref="Core.TimerList"/>.</summary>
    TimersChanged = 25,
    /// <summary>Place the front window with the built-in or custom window command named by the argument.</summary>
    Window = 26,
    /// <summary>Apply the saved window layout whose database id is the argument.</summary>
    WindowLayout = 27,
    /// <summary>Copy text marked confidential and restricted to the current device; clears after a timeout.</summary>
    CopyConcealed = 28,
    /// <summary>Show the system colour sampler with the panel hidden and report the colour to <see cref="Core.ColorPicked"/>.</summary>
    PickColor = 29,
    /// <summary>Paste a generated or transformed result into the frontmost app with temporary-paste markers.</summary>
    PasteResult = 30,
    /// <summary>Bring the open window identified by this opaque token to the front.</summary>
    FocusWindow = 31,
    /// <summary>Render the snippet template with <see cref="Core.RenderSnippet"/>, paste it, and place the caret.</summary>
    PasteSnippet = 32,
    /// <summary>Render the snippet template with <see cref="Core.RenderSnippet"/> and copy it.</summary>
    CopySnippet = 33,
    /// <summary>Press the menu bar item identified by this opaque token in the target app.</summary>
    PressMenuItem = 34,
    /// <summary>Open the system's dictionary app at the word or phrase in arg.</summary>
    ShowDefinition = 35,
    /// <summary>Open one or more paths with a named app (<c>mode LF app LF path (LF path)*</c>).</summary>
    OpenInApp = 36,
    /// <summary>Switch to Output scope and start the shell run key before the first LF in arg.</summary>
    RunWithOutput = 37,
    /// <summary>Open a terminal tab, window, profile, or command described by five LF-separated fields in arg.</summary>
    OpenTerminal = 38,
    /// <summary>Hide the panel, then call <see cref="Core.FetchSecret"/> with the decimal request id in arg.</summary>
    CopySecret = 39,
    /// <summary>Turn the search field into a password field for the provider in arg.</summary>
    AskMasterPassword = 40,
    /// <summary>Open a URL or path with a named app (<c>launch LF target</c>).</summary>
    OpenWith = 41,
    /// <summary>Render quicklink id with <see cref="Core.RenderQuicklink"/> and open the result.</summary>
    OpenQuicklink = 42,
    /// <summary>Paste clipboard item in an explicit format (<c>hex LF format</c>).</summary>
    PasteClipAs = 43,
    /// <summary>Paste clipboard item with temporary-paste markers (Paste Sequentially).</summary>
    PasteClipUnrecorded = 44,
    /// <summary>Show the QR code view for UTF-8 text in arg.</summary>
    ShowQrCode = 45,
    /// <summary>Connect or disconnect a paired Bluetooth device (<c>connect|disconnect</c>, LF, address).</summary>
    SetBluetoothConnection = 46,
    /// <summary>Join a Wi-Fi network using OS-held credentials (arg is SSID).</summary>
    JoinWifiNetwork = 47,
    /// <summary>Ask the OS once for Location access so Wi-Fi network names become visible.</summary>
    AllowWifiNames = 48,
    /// <summary>Hide the panel and open Settings at the plugin whose id is arg.</summary>
    OpenPluginSettings = 49,
    /// <summary>The core queued a store task; the panel stays and StoreChanged follows.</summary>
    StoreTask = 50,
    /// <summary>Enter StoreSource scope for the plugin id in Arg.</summary>
    OpenStoreSource = 51,
    /// <summary>Prompt for a plugin folder, prepare a publish draft off UI, and open store-publish.</summary>
    PublishPlugin = 52,
    /// <summary>Show page number after LF for plugin id before LF; 0 returns to scope rows.</summary>
    ShowPage = 53,
    /// <summary>Hide the launcher panel.</summary>
    HidePanel = 54,
    /// <summary>Save file at absolute path before LF with suggested name after LF.</summary>
    SaveFile = 55,
    /// <summary>Open an app-object scope named before LF through the route after LF.</summary>
    OpenAppObjects = 56,
    /// <summary>Create a plugin from template id before LF and name after LF.</summary>
    CreatePlugin = 57,
    /// <summary>Toggle play/pause on the player identified by its token; the panel hides first.</summary>
    TogglePlayback = 58,
    /// <summary>Open the URL in arg inside Flash's web panel; the launcher stays.</summary>
    OpenWebPanel = 59,
    /// <summary>Switch to, reload, close, or allow listing for a browser tab; arg is LF-delimited fields.</summary>
    BrowserTab = 60,
    /// <summary>Write the image transiently (`&lt;kind&gt;\n&lt;path&gt;`), paste, and restore; panel hides first.</summary>
    PasteImage = 61,
    /// <summary>Resolve the newest screenshot off-main (<c>"paste"</c> or <c>"copy"</c>) and perform its action.</summary>
    LatestScreenshot = 62,
    /// <summary>Core runs a calendar task (<c>"refresh"</c>). Panel stays open.</summary>
    CalendarTask = 63,
    /// <summary>Open the native Calendar day/week window (optional event item key or empty).</summary>
    OpenCalendarWindow = 64,
    /// <summary>Mark the reminder identified by its token complete; the panel remains open.</summary>
    CompleteReminder = 70,
    /// <summary>Mark the session-completed reminder identified by its token open again; the panel remains open.</summary>
    ReopenReminder = 71,
    /// <summary>Create a new reminder with trimmed title in the default list and hide the panel.</summary>
    AddReminder = 72,
    /// <summary>Open the note identified by its token in the notes app and bring it forward; the panel hides first.</summary>
    ShowAppNote = 73,
    /// <summary>Create a new note with this text in the default folder and open it; the panel hides first.</summary>
    CreateAppNote = 74,
    /// <summary>Activate the Clean Keyboard lock overlay; the panel hides first.</summary>
    CleanKeyboard = 75,
    /// <summary>Open the floating Notes &amp; Tasks window (arg: note id, "new", "tab:tasks", "task:&lt;id&gt;", or empty).</summary>
    OpenFlashNotesWindow = 76,
    /// <summary>Quick-added a local Flash task (arg: created task id); the panel stays open and refreshes.</summary>
    QuickAddFlashTask = 77,
}

/// <summary>What the app does for a picked row. The app performs it; the core only decides.</summary>
public readonly record struct FlashAction(FlashActionKind Kind, string Argument)
{
    /// <summary>The native kind as is, without a check: a kind this build does not name passes through as its
    /// number, so a newer core never makes the wrapper throw.</summary>
    internal static FlashAction FromNative(uint kind, string argument) => new((FlashActionKind)kind, argument);
}

public sealed partial class Core
{
    /// <summary>Queues a search and returns its query number at once; the block arrives as a <see cref="ResultsEvent"/>.
    /// Text over 1024 UTF-8 bytes (16 KiB in a plugin scope whose latest reply asked for multiline input) is cut at the
    /// last whole character and searched. <paramref name="plugin"/> is the id
    /// of the installed plugin a <see cref="SearchScope.Plugin"/> search looks in, and is ignored in every other scope;
    /// an empty one there throws InvalidArgument.</summary>
    public unsafe ulong Search(
        string text, SearchScope scope = SearchScope.Root, uint limit = 0, uint offset = 0,
        string plugin = "", ClipKinds clipKinds = ClipKinds.All, string tag = "",
        string filter = "", string cursor = "")
    {
        ArgumentNullException.ThrowIfNull(text);
        ArgumentNullException.ThrowIfNull(plugin);
        ArgumentNullException.ThrowIfNull(tag);
        ArgumentNullException.ThrowIfNull(filter);
        ArgumentNullException.ThrowIfNull(cursor);
        var bytes = Encoding.UTF8.GetBytes(text);
        var id = Encoding.UTF8.GetBytes(plugin);
        var tagBytes = Encoding.UTF8.GetBytes(tag);
        var filterBytes = Encoding.UTF8.GetBytes(filter);
        var cursorBytes = Encoding.UTF8.GetBytes(cursor);
        ulong queryNo = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        fixed (byte* idPtr = id)
        fixed (byte* tagPtr = tagBytes)
        fixed (byte* filterPtr = filterBytes)
        fixed (byte* cursorPtr = cursorBytes)
        {
            var request = new FlashSearchRequest
            {
                struct_size = (uint)sizeof(FlashSearchRequest),
                text = new FlashStr { ptr = ptr, len = (nuint)bytes.Length },
                scope = (uint)scope,
                limit = limit,
                offset = offset,
                plugin = new FlashStr { ptr = idPtr, len = (nuint)id.Length },
                clip_kinds = (uint)clipKinds,
                reserved = 0,
                tag = new FlashStr { ptr = tagPtr, len = (nuint)tagBytes.Length },
                filter = new FlashStr { ptr = filterPtr, len = (nuint)filterBytes.Length },
                cursor = new FlashStr { ptr = cursorPtr, len = (nuint)cursorBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_search(lease.Raw, &request, &queryNo, &error);
        }
        FlashException.Check(status, error);
        return queryNo;
    }

    /// <summary>The action for <paramref name="row"/> of block <paramref name="blockNo"/> of <paramref name="queryNo"/>,
    /// the latest delivered query; pass the <see cref="ResultBlock.BlockNo"/> the row was read from.</summary>
    public unsafe FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary)
    {
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_activate(lease.Raw, queryNo, blockNo, row, (uint)pick, &action, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            // The app owns the native string; it is copied above and freed here either way.
            NativeMethods.flash_string_free(action.arg);
        }
    }

    /// <summary>Tells the core that the panel left <paramref name="scope"/> so any plugin holding
    /// an on-demand list for that scope releases it and cancels any running load.</summary>
    public unsafe void ScopeLeft(SearchScope scope)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_scope_left(lease.Raw, (uint)scope, &error);
        }
        FlashException.Check(status, error);
    }
}
