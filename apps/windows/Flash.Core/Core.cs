using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Something the core finished later than the call that caused it.</summary>
public abstract record FlashEvent;

/// <summary>A result block is ready. The receiver owns it and must dispose it.</summary>
public sealed record ResultsEvent(ResultBlock Block) : FlashEvent;

/// <summary>The data under the last search changed; run it again.</summary>
public sealed record ResultsStaleEvent : FlashEvent;

/// <summary>The settings of <paramref name="Section"/> changed, by a hand edit of config.toml or <see cref="Core.SetSetting"/>.</summary>
public sealed record SettingsChangedEvent(string Section) : FlashEvent;

/// <summary>A background error no call returned: a damaged database moved aside, a broken config.toml, a write that failed.</summary>
public sealed record BackgroundErrorEvent(FlashException Error) : FlashEvent;

/// <summary>A form page's errors, suggestions, or submitting state changed; re-read <see cref="Core.PageState"/>.</summary>
public sealed record PageStateEvent(string Plugin, uint PageNo) : FlashEvent;

/// <summary>A fetched plugin image finished loading or failed; re-call <see cref="Core.ImageOpen"/>.</summary>
public sealed record PluginImageEvent(string Plugin, string ImageRef) : FlashEvent;

/// <summary>The decimal separator the calculator uses.</summary>
public enum DecimalSeparator
{
    /// <summary>A dot, with comma grouping in shown results.</summary>
    Dot,
    /// <summary>A comma, with dot grouping in shown results.</summary>
    Comma,
}

/// <summary>Opt-in core features enabled at start-up (<c>FLASH_CONFIG_FLAG_*</c> bits).</summary>
[Flags]
public enum CoreFeatures : ulong
{
    /// <summary>No opt-in features enabled.</summary>
    None = 0,
    /// <summary>Root blocks end with fallback rows.</summary>
    Fallbacks = NativeMethods.FLASH_CONFIG_FLAG_FALLBACKS,
    /// <summary>Seed Google and DuckDuckGo quicklinks once per database.</summary>
    SeedWebSearches = NativeMethods.FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES,
    /// <summary>App rows list extended app actions.</summary>
    AppActions = NativeMethods.FLASH_CONFIG_FLAG_APP_ACTIONS,
    /// <summary>File and folder rows list extended file actions.</summary>
    FileActions = NativeMethods.FLASH_CONFIG_FLAG_FILE_ACTIONS,
    /// <summary>Clipboard rows list Pin/Unpin and Paste as Plain Text.</summary>
    ClipActions = NativeMethods.FLASH_CONFIG_FLAG_CLIP_ACTIONS,
    /// <summary>Enable media system commands.</summary>
    MediaCommands = NativeMethods.FLASH_CONFIG_FLAG_MEDIA_COMMANDS,
    /// <summary>Enable app-wide system commands.</summary>
    AppCommands = NativeMethods.FLASH_CONFIG_FLAG_APP_COMMANDS,
    /// <summary>Enable Toggle Hidden Files.</summary>
    HiddenFilesCommand = NativeMethods.FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND,
    /// <summary>Lists this OS's System Settings panes / Settings pages in the root list.</summary>
    SettingsPanes = NativeMethods.FLASH_CONFIG_FLAG_SETTINGS_PANES,
    /// <summary>Lists macOS Apple Shortcuts in the root list; invalid off macOS.</summary>
    AppleShortcuts = NativeMethods.FLASH_CONFIG_FLAG_APPLE_SHORTCUTS,
    /// <summary>Enable Kill Process, Processes scope, and process end actions.</summary>
    Processes = NativeMethods.FLASH_CONFIG_FLAG_PROCESSES,
    /// <summary>Enable Switch Audio Output/Input, audio scopes, and SetAudioDevice.</summary>
    AudioDevices = NativeMethods.FLASH_CONFIG_FLAG_AUDIO_DEVICES,
    /// <summary>Enable Timers command, timers root rows, Timers scope, and TimersChanged.</summary>
    Timers = NativeMethods.FLASH_CONFIG_FLAG_TIMERS,
    /// <summary>Enable the Selected Text command, text scope and text input APIs.</summary>
    SelectedText = NativeMethods.FLASH_CONFIG_FLAG_SELECTED_TEXT,
    /// <summary>Enable window management built-in and custom commands.</summary>
    Windows = NativeMethods.FLASH_CONFIG_FLAG_WINDOWS,
    /// <summary>Enable saved window layouts.</summary>
    WindowLayouts = NativeMethods.FLASH_CONFIG_FLAG_WINDOW_LAYOUTS,
    /// <summary>Rows list Disable and Reset Ranking in row action menus.</summary>
    RowControls = NativeMethods.FLASH_CONFIG_FLAG_ROW_CONTROLS,
    /// <summary>Enable the UUID commands, devtools rows, CopyConcealed, and PasteResult.</summary>
    DevTools = NativeMethods.FLASH_CONFIG_FLAG_DEV_TOOLS,
    /// <summary>Enable Pick Color command, PickColor action, and ColorPicked.</summary>
    ColorPicker = NativeMethods.FLASH_CONFIG_FLAG_COLOR_PICKER,
    /// <summary>Enable Switch Windows, OpenWindows scope, FocusWindow, and open-window row actions.</summary>
    OpenWindows = NativeMethods.FLASH_CONFIG_FLAG_OPEN_WINDOWS,
    /// <summary>At most one entry per row-action list carries IsTertiary.</summary>
    TertiaryKey = NativeMethods.FLASH_CONFIG_FLAG_TERTIARY_KEY,
    /// <summary>Enable snippet placeholder templates, ExpandTemplate, PasteSnippet, CopySnippet, and RenderSnippet.</summary>
    SnippetTemplates = NativeMethods.FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES,
    /// <summary>Enable Search Menu Items, MenuItems scope, and PressMenuItem.</summary>
    MenuItems = NativeMethods.FLASH_CONFIG_FLAG_MENU_ITEMS,
    /// <summary>Linkable rows list Copy Link in row action menus.</summary>
    LinkEntries = NativeMethods.FLASH_CONFIG_FLAG_LINK_ENTRIES,
    /// <summary>Enable Translate and Define Word scopes, Lookup rows, and ShowDefinition.</summary>
    Lookups = NativeMethods.FLASH_CONFIG_FLAG_LOOKUPS,
    /// <summary>Enable calculator history recording, Calculator scope, and history actions.</summary>
    CalculatorHistory = NativeMethods.FLASH_CONFIG_FLAG_CALC_HISTORY,
    /// <summary>Enable Editor Projects and Obsidian integrations, their scopes, and OpenInApp.</summary>
    Integrations = NativeMethods.FLASH_CONFIG_FLAG_INTEGRATIONS,
    /// <summary>Enable Run Shell Command, > root rows, Output scope, and RunWithOutput.</summary>
    Shell = NativeMethods.FLASH_CONFIG_FLAG_SHELL,
    /// <summary>Enable terminal rows, OpenTerminal, and TerminalOpenAction.</summary>
    Terminals = NativeMethods.FLASH_CONFIG_FLAG_TERMINALS,
    /// <summary>Enable package manager rows and Packages scope.</summary>
    Packages = NativeMethods.FLASH_CONFIG_FLAG_PACKAGES,
    /// <summary>Enable 1Password entry command, OnePassword scope, CopySecret, Username pick, and SecretReady.</summary>
    OnePassword = NativeMethods.FLASH_CONFIG_FLAG_ONEPASSWORD,
    /// <summary>Enable Bitwarden entry commands, Bitwarden scope, AskMasterPassword, VaultState, and unlock/lock/expire.</summary>
    Bitwarden = NativeMethods.FLASH_CONFIG_FLAG_BITWARDEN,
    /// <summary>Enable snippet/quicklink tags, keyword-less snippets, path quicklinks, Open With, and scopes.</summary>
    TextRecords = NativeMethods.FLASH_CONFIG_FLAG_TEXT_RECORDS,
    /// <summary>Enable delimiter-triggered and within-word snippet expansion modes.</summary>
    SnippetExpansionModes = NativeMethods.FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES,
    /// <summary>Enable argument fields on snippets, quicklinks, and commands.</summary>
    Arguments = NativeMethods.FLASH_CONFIG_FLAG_ARGUMENTS,
    /// <summary>Enable clipboard tools (Rename, Edit, Save as Snippet, Delete Recent, Paste as, Paste Sequentially).</summary>
    ClipTools = NativeMethods.FLASH_CONFIG_FLAG_CLIP_TOOLS,
    /// <summary>Enable Copy Text from QR Code on image clips.</summary>
    QrDecode = NativeMethods.FLASH_CONFIG_FLAG_QR_DECODE,
    /// <summary>Enable QR code generation.</summary>
    QrCodes = NativeMethods.FLASH_CONFIG_FLAG_QR_CODES,
    /// <summary>Enable System Monitor command and Monitor scope.</summary>
    Monitor = NativeMethods.FLASH_CONFIG_FLAG_MONITOR,
    /// <summary>Enable IP Address command and IpAddresses scope.</summary>
    IpAddresses = NativeMethods.FLASH_CONFIG_FLAG_IP_ADDRESSES,
    /// <summary>Enable Speed Test command and SpeedTest scope (macOS only).</summary>
    SpeedTest = NativeMethods.FLASH_CONFIG_FLAG_SPEED_TEST,
    /// <summary>Enable Bluetooth Devices command, Bluetooth scope, and SetBluetoothConnection.</summary>
    Bluetooth = NativeMethods.FLASH_CONFIG_FLAG_BLUETOOTH,
    /// <summary>Enable Wi-Fi and Toggle Wi-Fi commands, Wifi scope, JoinWifiNetwork, and AllowWifiNames.</summary>
    Wifi = NativeMethods.FLASH_CONFIG_FLAG_WIFI,
    /// <summary>Enable Toggle Dark Mode in the command table.</summary>
    DarkModeCommand = NativeMethods.FLASH_CONFIG_FLAG_DARK_MODE_COMMAND,
    /// <summary>App stores plugin secrets in the OS keychain and answers PluginSecretsWanted.</summary>
    PluginSecrets = NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_SECRETS,
    /// <summary>Enable account sync (<c>flash_sync_*</c> exports and <c>[sync]</c> settings).</summary>
    Sync = NativeMethods.FLASH_CONFIG_FLAG_SYNC,
    /// <summary>Enable the in-app Plugin Store commands, scopes, notices, and detail/publish APIs.</summary>
    Store = NativeMethods.FLASH_CONFIG_FLAG_STORE,
    /// <summary>App draws plugin layouts (grid, agenda), pushed pages, and forms.</summary>
    PluginViews = NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_VIEWS,
    /// <summary>Enable Finder / Explorer Selection command, file-selection scope, and Show Info / Properties.</summary>
    FileSelection = NativeMethods.FLASH_CONFIG_FLAG_FILE_SELECTION,
    /// <summary>Enable currency, crypto, and public IP rows and the lazy rates worker.</summary>
    Rates = NativeMethods.FLASH_CONFIG_FLAG_RATES,
    /// <summary>App draws plugin menu-bar / tray items.</summary>
    PluginMenuBar = NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR,
    /// <summary>App supports the Create Plugin command and templates scope.</summary>
    CreatePlugin = NativeMethods.FLASH_CONFIG_FLAG_CREATE_PLUGIN,
    /// <summary>Enable Current Tab command, front-tab scope, and Add to Reading List.</summary>
    FrontTab = NativeMethods.FLASH_CONFIG_FLAG_FRONT_TAB,
    /// <summary>Enable Now Playing command, now-playing scope, TogglePlayback, and track row actions.</summary>
    NowPlaying = NativeMethods.FLASH_CONFIG_FLAG_NOW_PLAYING,
    /// <summary>Enable Search Browser History and Search Bookmarks scopes and commands.</summary>
    Browsers = NativeMethods.FLASH_CONFIG_FLAG_BROWSERS,
    /// <summary>Enable Search Tabs command, BrowserTabs scope, and tab feed (macOS).</summary>
    BrowserTabs = NativeMethods.FLASH_CONFIG_FLAG_BROWSER_TABS,
    /// <summary>Enable Flash's web panel, web history scope, quicklink open-in-Flash, and plugin panel target.</summary>
    WebPanel = NativeMethods.FLASH_CONFIG_FLAG_WEB_PANEL,
    /// <summary>Enable external plugin OAuth sign-in, grant management, and <c>auth.token</c>.</summary>
    PluginOAuth = NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_OAUTH,
    /// <summary>Enable Screenshots scope and Paste/Copy Latest Screenshot commands.</summary>
    Screenshots = NativeMethods.FLASH_CONFIG_FLAG_SCREENSHOTS,
    /// <summary>Enable the Screen Capture commands (macOS and Windows); on macOS also <c>capture:*</c> runs and image text requests.</summary>
    Capture = NativeMethods.FLASH_CONFIG_FLAG_CAPTURE,
    /// <summary>Enable the <c>native.text_in_images</c> store entry, background OCR, and <c>Pick.ImageText</c>.</summary>
    TextInImages = NativeMethods.FLASH_CONFIG_FLAG_TEXT_IN_IMAGES,
    /// <summary>Enable native Calendar accounts, Up Next, My Schedule, and cached events.</summary>
    Calendar = NativeMethods.FLASH_CONFIG_FLAG_CALENDAR,
    /// <summary>Enable Search Contacts command, Contacts scope, and contacts feed (macOS).</summary>
    Contacts = NativeMethods.FLASH_CONFIG_FLAG_CONTACTS,
}

/// <summary>Extension opt-in core features written to <c>FlashConfig.flags2</c>.</summary>
[Flags]
public enum CoreFeatures2 : ulong
{
    /// <summary>No extension features enabled.</summary>
    None = 0,
    /// <summary>Enable Search Reminders and Add Reminder commands, Reminders scopes, and reminders feed (macOS).</summary>
    Reminders = NativeMethods.FLASH_CONFIG_FLAG2_REMINDERS,
    /// <summary>Enable OS notes search command, <see cref="SearchScope.AppNotes"/> scope, and notes feed.</summary>
    AppNotes = NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTES,
    /// <summary>Enable OS notes create command, <see cref="SearchScope.AppNoteCreate"/> scope, create row, and fallback; requires <see cref="AppNotes"/>.</summary>
    AppNoteCreate = NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTE_CREATE,
    /// <summary>Enable Search Emoji command and <see cref="SearchScope.Emoji"/> scope.</summary>
    Emoji = NativeMethods.FLASH_CONFIG_FLAG2_EMOJI,
    /// <summary>Enable !bang shortcuts and Downloads / Recent Files / Clean Keyboard commands.</summary>
    SmallWins = NativeMethods.FLASH_CONFIG_FLAG2_SMALL_WINS,
    /// <summary>Enable first-party floating Markdown Notes and Flash Tasks.</summary>
    Notes = NativeMethods.FLASH_CONFIG_FLAG2_NOTES,

    /// <summary>Enable Folder Drill-Down, Large &amp; Old Files, Git Repos, SSH Hosts, and Cron &amp; Regex Tester.</summary>
    Pack16A = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_A,

    /// <summary>Enable Core &amp; OS system capability bridges for plugins (<c>api &gt;= 1.9</c>, <c>permissions.system</c>).</summary>
    PluginCoreCaps = NativeMethods.FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS,

    /// <summary>Enable multi-command plugins (<c>api &gt;= 1.11</c>, <c>commands[]</c>, inline args, intervals, fallbacks).</summary>
    PluginCommands = NativeMethods.FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS,

    /// <summary>Enable rich plugin UI surfaces (<c>api &gt;= 1.12</c>: split view, sections, dropdown, pagination, toast/HUD, V3 actions).</summary>
    PluginRichUi = NativeMethods.FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI,
    /// <summary>API 1.14 composable native visual primitives (gauges, ranges, compass, contrast, Bento placement).</summary>
    PluginVisuals = NativeMethods.FLASH_CONFIG_FLAG2_PLUGIN_VISUALS,

    /// <summary>Enable File Buffer and Batch Rename (<see cref="SearchScope.FileBuffer"/> and <see cref="SearchScope.BatchRename"/>).</summary>
    Pack16B = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_B,

    /// <summary>Enable Local Docker Control and RAM-only Paste Stack (<c>FLASH_CONFIG_FLAG2_PACK16_C</c>).</summary>
    Pack16C = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_C,

    /// <summary>Enable Workspaces scene launcher (<see cref="SearchScope.Workspaces"/>).</summary>
    Pack16D = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_D,

    /// <summary>Enable App Shortcut Cheatsheet and offline 2FA / OTP (<see cref="SearchScope.ShortcutCheatsheet"/> and <see cref="SearchScope.Otp"/>).</summary>
    Pack16E = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_E,

    /// <summary>Enable Floating Web Docs and Hyper Key (<c>FLASH_CONFIG_FLAG2_PACK16_F</c>).</summary>
    Pack16F = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_F,

    /// <summary>Enable Fast Image Tools (<see cref="SearchScope.ImageTools"/>).</summary>
    Pack16G = NativeMethods.FLASH_CONFIG_FLAG2_PACK16_G,
    /// <summary>Enable Disk Space Map &amp; Dev Cache Hunter and File Integrity &amp; Hash Verifier (<c>FLASH_CONFIG_FLAG2_PACK36_A</c>).</summary>
    Pack36A = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_A,
    /// <summary>Enable Folder Rules and LAN Drop (<c>FLASH_CONFIG_FLAG2_PACK36_B</c>).</summary>
    Pack36B = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_B,
    /// <summary>Enable Hosts &amp; Local DNS Profiles and Env &amp; PATH Inspector (<c>FLASH_CONFIG_FLAG2_PACK36_C</c>).</summary>
    Pack36C = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_C,
    /// <summary>Enable Duplicate File Finder and One-Click Desktop Tidy (<c>FLASH_CONFIG_FLAG2_PACK30_A</c>).</summary>
    Pack30A = NativeMethods.FLASH_CONFIG_FLAG2_PACK30_A,
    /// <summary>Enable Startup Services Inspector and Universal Archive Inspector (<c>FLASH_CONFIG_FLAG2_PACK36_D</c>).</summary>
    Pack36D = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_D,
    /// <summary>Enable App Leftover Inspector and X.509 Certificate Inspector (<c>FLASH_CONFIG_FLAG2_PACK36_E</c>).</summary>
    Pack36E = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_E,
    /// <summary>Enable Project Folder Scaffolder and Password Entropy Auditor (<c>FLASH_CONFIG_FLAG2_PACK30_B</c>).</summary>
    Pack30B = NativeMethods.FLASH_CONFIG_FLAG2_PACK30_B,
    /// <summary>Enable Folder Diff and Offline .gitignore Generator (<c>FLASH_CONFIG_FLAG2_PACK36_F</c>).</summary>
    Pack36F = NativeMethods.FLASH_CONFIG_FLAG2_PACK36_F,
    /// <summary>Enable Markdown Formatter and CIDR Subnet Calculator (<c>FLASH_CONFIG_FLAG2_PACK30_C</c>).</summary>
    Pack30C = NativeMethods.FLASH_CONFIG_FLAG2_PACK30_C,
    /// <summary>Enable Offline .env Diff Validator and HTTP/cURL Inspector (<c>FLASH_CONFIG_FLAG2_PACK30_D</c>).</summary>
    Pack30D = NativeMethods.FLASH_CONFIG_FLAG2_PACK30_D,
    /// <summary>Enable searchable native host tool commands (<c>FLASH_CONFIG_FLAG2_HOST_TOOLS</c>).</summary>
    HostTools = NativeMethods.FLASH_CONFIG_FLAG2_HOST_TOOLS,
    /// <summary>Enable Flash Sparks autonomous coding agents and remote environments (<c>FLASH_CONFIG_FLAG2_AGENTS</c>).</summary>
    Agents = NativeMethods.FLASH_CONFIG_FLAG2_AGENTS,
}

/// <summary>Start-up options for <see cref="Core"/>.</summary>
public sealed record CoreConfig
{
    /// <summary>flash's data folder; created if missing.</summary>
    public required string DataDir { get; init; }

    /// <summary>Receives events; the receiver owns result blocks.</summary>
    public required Action<FlashEvent> OnEvent { get; init; }

    /// <summary>When set, events are posted through it (the WinUI app passes its
    /// DispatcherQueue context); otherwise they arrive on a core thread.</summary>
    public SynchronizationContext? Context { get; init; }

    /// <summary>What the calculator reads and writes; null means the current
    /// culture's. The core never reads the OS locale itself.</summary>
    public DecimalSeparator? DecimalSeparator { get; init; }

    /// <summary>Ends every root block with the fallback rows, whose actions are
    /// <see cref="FlashActionKind.SearchList"/> and <see cref="FlashActionKind.OpenUrl"/>; off until the app
    /// performs both.</summary>
    public bool Fallbacks { get; init; }

    /// <summary>Adds the Google and DuckDuckGo quicklinks once per database.</summary>
    public bool SeedWebSearches { get; init; }

    /// <summary>Opt-in core features enabled at start-up.</summary>
    public CoreFeatures Features { get; init; } = CoreFeatures.None;

    /// <summary>Optional 32-byte key from a secure RNG; required when
    /// <see cref="CoreFeatures.DevTools"/> is set.</summary>
    public byte[]? RandomKey { get; init; }

    /// <summary>Optional OS secret store and proxy callbacks; null disables accounts.</summary>
    public ICoreHostServices? HostServices { get; init; }

    /// <summary>Enables plugin views (grid, agenda, detail, reading, form).</summary>
    public bool PluginViews { get; init; }

    /// <summary>Extension opt-in core features enabled at start-up.</summary>
    public CoreFeatures2 Features2 { get; init; } = CoreFeatures2.None;

    /// <summary>Absolute path to the <c>flash-box</c> sandbox helper; null or empty leaves sandboxed
    /// plugins in <see cref="PluginState.NoBox"/>.</summary>
    public string? BoxHelper { get; init; }
}

/// <summary>The core handle. Every member is safe to call from any thread.</summary>
/// <remarks>Dispose it when done: the event handler is reachable from a GC handle until then, so a
/// handler that captures this Core keeps it from ever being collected.</remarks>
public sealed partial class Core : IDisposable
{
    private sealed record Listener(Action<FlashEvent> OnEvent, SynchronizationContext? Context);

    private readonly CoreHandle _handle;

    /// <summary>Creates a core using <paramref name="options"/>.</summary>
    public unsafe Core(CoreConfig options)
    {
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(options.DataDir);
        ArgumentNullException.ThrowIfNull(options.OnEvent);
        var listener = GCHandle.Alloc(new Listener(options.OnEvent, options.Context));
        GCHandle hostHandle = options.HostServices is not null ? GCHandle.Alloc(options.HostServices) : default;
        try
        {
            var path = Encoding.UTF8.GetBytes(options.DataDir);
            var boxPath = string.IsNullOrEmpty(options.BoxHelper) ? [] : Encoding.UTF8.GetBytes(options.BoxHelper);
            Native.FlashCore* created = null;
            FlashError* error = null;
            FlashHostServices hostTable = hostHandle.IsAllocated ? HostServicesTrampolines.MakeTable(hostHandle) : default;
            fixed (byte* dir = path)
            fixed (byte* box = boxPath)
            {
                var config = new FlashConfig
                {
                    struct_size = (uint)sizeof(FlashConfig),
                    data_dir = new FlashStr { ptr = dir, len = (nuint)path.Length },
                    // An empty array pins as NULL with length 0, which the core reads as "no helper".
                    box_helper = new FlashStr { ptr = box, len = (nuint)boxPath.Length },
                    callback = &OnNativeEvent,
                    ctx = (void*)GCHandle.ToIntPtr(listener),
                    decimal_separator = (options.DecimalSeparator ?? CurrentDecimalSeparator()) == DecimalSeparator.Comma
                        ? (uint)','
                        : '.',
                    flags = (ulong)options.Features
                        | (options.Fallbacks ? NativeMethods.FLASH_CONFIG_FLAG_FALLBACKS : 0UL)
                        | (options.SeedWebSearches ? NativeMethods.FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES : 0UL)
                        | (options.PluginViews ? NativeMethods.FLASH_CONFIG_FLAG_PLUGIN_VIEWS : 0UL),
                    flags2 = (ulong)options.Features2,
                    host_services = hostHandle.IsAllocated ? &hostTable : null,
                };
                if (options.RandomKey is { Length: > 0 })
                {
                    if (options.RandomKey.Length != 32)
                    {
                        throw new ArgumentException("randomKey must be 32 bytes.", nameof(options));
                    }

                    for (var i = 0; i < 32; i++)
                    {
                        config.random_key[i] = options.RandomKey[i];
                    }
                }

                FlashException.Check(NativeMethods.flash_core_new(&config, &created, &error), error);
            }
            _handle = new CoreHandle((nint)created, listener, hostHandle);
        }
        catch
        {
            listener.Free();
            if (hostHandle.IsAllocated)
            {
                hostHandle.Free();
            }
            throw;
        }
    }

    /// <summary>The current culture's separator; anything the core does not know means a dot.</summary>
    private static DecimalSeparator CurrentDecimalSeparator() =>
        CultureInfo.CurrentCulture.NumberFormat.NumberDecimalSeparator == "," ? DecimalSeparator.Comma : DecimalSeparator.Dot;

    /// <summary>Keeps the native core alive for one native call: <c>using var lease = core.Acquire();</c>.</summary>
    /// <exception cref="ObjectDisposedException">The core was already disposed.</exception>
    internal CoreLease Acquire() => new(_handle);

    /// <summary>Frees the core, then the callback context: free joins the core threads first.</summary>
    public void Dispose() => _handle.Dispose();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    // Internal, not private, so the tests can drive it with a kind no build sends.
    internal static unsafe void OnNativeEvent(void* ctx, uint kind, void* payload)
    {
        // An exception must never unwind into Rust; a broken event is dropped instead.
        ResultBlock? block = null;
        try
        {
            FlashEvent flashEvent;
            if (kind == (uint)FlashEventKind.ResultsStale)
            {
                flashEvent = new ResultsStaleEvent();
            }
            else if (kind == (uint)FlashEventKind.SettingsChanged && payload != null)
            {
                // Borrowed for this call only: copied before any hop, never freed.
                flashEvent = new SettingsChangedEvent(Strings.Read(*(FlashStr*)payload));
            }
            else if (kind == (uint)FlashEventKind.IndexProgress && payload != null)
            {
                // Borrowed for this call only: copied before any hop, never freed.
                flashEvent = new IndexProgressEvent(IndexStatus.Copy(*(FlashIndexStatus*)payload));
            }
            else if (kind == (uint)FlashEventKind.ShortcutsDanglingChanged && payload != null)
            {
                // Borrowed for this call only: copied before any hop, never freed.
                var counts = (FlashShortcutsDangling*)payload;
                flashEvent = new ShortcutsDanglingChangedEvent(new DanglingShortcuts(counts->aliases, counts->hotkeys));
            }
            else if (kind == (uint)FlashEventKind.PluginAction && payload != null)
            {
                // Borrowed for this call only: copied before any hop, never freed.
                flashEvent = PluginActionEvent.Copy((FlashPluginActionEvent*)payload);
            }
            else if (kind == (uint)FlashEventKind.PluginsChanged)
            {
                flashEvent = new PluginsChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.ProgramDone && payload != null)
            {
                var raw = *(FlashProgramDone*)payload;
                var message = raw.struct_size >= (uint)sizeof(FlashProgramDone)
                    ? Strings.Read(raw.message)
                    : string.Empty;
                flashEvent = new ProgramDoneEvent((ProgramOutcome)raw.outcome, raw.run_id, raw.plugin, raw.exit_code, message);
            }
            else if (kind == (uint)FlashEventKind.SecretReady && payload != null)
            {
                flashEvent = SecretReadyEvent.Copy(*(FlashSecretReady*)payload);
            }
            else if (kind == (uint)FlashEventKind.VaultState && payload != null)
            {
                flashEvent = VaultStateEvent.Copy(*(FlashVaultState*)payload);
            }
            else if (kind == (uint)FlashEventKind.AccountChanged && payload != null)
            {
                var raw = *(FlashAccountChange*)payload;
                flashEvent = new AccountChangedEvent((AccountNotices)raw.notices);
            }
            else if (kind == (uint)FlashEventKind.CalendarChanged && payload != null)
            {
                var raw = *(FlashCalendarChange*)payload;
                flashEvent = new CalendarChangedEvent((CalendarNotices)raw.notices);
            }
            else if (kind == (uint)FlashEventKind.NotesChanged)
            {
                flashEvent = new NotesChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.FocusChanged)
            {
                flashEvent = new FocusChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.DictationChanged)
            {
                flashEvent = new DictationChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.AiChanged)
            {
                flashEvent = new AiChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.McpChanged)
            {
                flashEvent = new McpChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.BrowserBridgeChanged)
            {
                flashEvent = new BrowserBridgeChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.StudioChanged)
            {
                flashEvent = new StudioChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.AgentsChanged)
            {
                flashEvent = new AgentsChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.PluginSecretsWanted && payload != null)
            {
                flashEvent = new PluginSecretsWantedEvent(Strings.Read(*(FlashStr*)payload));
            }
            else if (kind == (uint)FlashEventKind.SyncChanged)
            {
                flashEvent = new SyncChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.StoreChanged)
            {
                flashEvent = new StoreChangedEvent();
            }
            else if (kind == (uint)FlashEventKind.StoreNotice && payload != null)
            {
                flashEvent = StoreNoticeEvent.Copy((FlashStoreNoticeEvent*)payload);
            }
            else if (kind == (uint)FlashEventKind.Error && payload != null)
            {
                flashEvent = new BackgroundErrorEvent(FlashException.Copy((FlashError*)payload));
            }
            else if (kind == (uint)FlashEventKind.PageState && payload != null)
            {
                var ev = (FlashPageEvent*)payload;
                flashEvent = new PageStateEvent(Strings.Read(ev->plugin), ev->page_no);
            }
            else if (kind == (uint)FlashEventKind.PluginImage && payload != null)
            {
                var ev = (FlashImageEvent*)payload;
                flashEvent = new PluginImageEvent(Strings.Read(ev->plugin), Strings.Read(ev->image_ref));
            }
            else if (kind == (uint)FlashEventKind.PluginMenuChanged && payload != null)
            {
                flashEvent = new PluginMenuChangedEvent(Strings.Read(*(FlashStr*)payload));
            }
            else if (kind == (uint)FlashEventKind.OauthChanged && payload != null)
            {
                flashEvent = new OAuthChangedEvent(Strings.Read(*(FlashStr*)payload));
            }
            else if (kind == (uint)FlashEventKind.ImageTextWanted && payload != null)
            {
                var rawBytes = (byte*)payload;
                uint structSize = *(uint*)rawBytes;
                int levelOffset = (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.level));
                if (structSize < (uint)levelOffset)
                {
                    return;
                }
                var purpose = (ImageTextPurpose)(*(uint*)(rawBytes + (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.purpose))));
                if (!Enum.IsDefined(purpose))
                {
                    return;
                }
                ulong requestId = *(ulong*)(rawBytes + (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.request_id)));
                var path = Strings.Read(*(FlashStr*)(rawBytes + (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.path))));
                var level = ImageTextLevel.Accurate;
                if (structSize >= (uint)sizeof(FlashImageTextRequest))
                {
                    var rawLevel = (ImageTextLevel)(*(uint*)(rawBytes + levelOffset));
                    if (Enum.IsDefined(rawLevel))
                    {
                        level = rawLevel;
                    }
                }
                flashEvent = new ImageTextWantedEvent(purpose, requestId, path, level);
            }
            else if (kind == (uint)FlashEventKind.PluginHostCall && payload != null)
            {
                var rawBytes = (byte*)payload;
                uint structSize = *(uint*)rawBytes;
                if (structSize < (uint)sizeof(FlashPluginHostCallEvent))
                {
                    return;
                }
                var ev = (FlashPluginHostCallEvent*)payload;
                var op = (PluginHostOp)ev->op_kind;
                if (!Enum.IsDefined(op))
                {
                    return;
                }
                flashEvent = new PluginHostCallEvent(
                    ev->req_id,
                    op,
                    Strings.Read(ev->plugin_id),
                    Strings.Read(ev->payload));
            }
            else if (kind == (uint)FlashEventKind.PluginToast && payload != null)
            {
                var rawBytes = (byte*)payload;
                uint structSize = *(uint*)rawBytes;
                if (structSize < (uint)sizeof(FlashPluginToastEvent))
                {
                    return;
                }
                var ev = (FlashPluginToastEvent*)payload;
                var style = Enum.IsDefined((PluginToastStyle)ev->style)
                    ? (PluginToastStyle)ev->style
                    : PluginToastStyle.Success;
                flashEvent = new PluginToastEvent(
                    Strings.Read(ev->plugin),
                    Strings.Read(ev->id),
                    style,
                    ev->is_hud != 0,
                    Strings.Read(ev->title),
                    Strings.Read(ev->message),
                    Strings.Read(ev->icon));
            }
            else if (kind == (uint)FlashEventKind.Results && payload != null)
            {
                block = ResultBlock.Take((FlashResultHeader*)payload);
                flashEvent = new ResultsEvent(block);
            }
            else
            {
                // An unknown kind's payload has an unknown owner, so it is neither read nor freed.
                return;
            }
            var listener = (Listener)GCHandle.FromIntPtr((nint)ctx).Target!;
            if (listener.Context is { } context)
            {
                context.Post(static state => ((Delivery)state!).Run(), new Delivery(listener, flashEvent));
            }
            else
            {
                Deliver(listener, flashEvent);
            }
        }
        catch (Exception)
        {
            // Nothing to report to: the app's handler is the only listener. Still, the block is
            // ours to free whenever the handler failed or never got it; Dispose is idempotent.
            block?.Dispose();
        }
    }

    private sealed record Delivery(Listener Listener, FlashEvent Event)
    {
        public void Run() => Deliver(Listener, Event);
    }

    // On the UI thread the exception still reaches the app's own handler; the block is freed first.
    private static void Deliver(Listener listener, FlashEvent flashEvent)
    {
        try
        {
            listener.OnEvent(flashEvent);
        }
        catch
        {
            (flashEvent as ResultsEvent)?.Block.Dispose();
            throw;
        }
    }
}
