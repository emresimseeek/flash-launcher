using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using Flash.Kit.App;
using Flash.Kit.HotKey;
using Flash.Kit.Secrets;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed partial class LifecycleTests
{
    internal sealed class RecordingQuit : IQuitSteps
    {
        public List<string> Calls { get; } = [];

        public string? Throws { get; init; }

        private void Call([CallerMemberName] string name = "")
        {
            Calls.Add(name);
            if (name == Throws)
            {
                throw new InvalidOperationException(name);
            }
        }

        public void StopFiles() => Call();

        public void CloseWindows() => Call();

        public void StopKeyWatcher() => Call();

        public void StopClipboard() => Call();

        public void ReleaseCommandHotkeys() => Call();

        public void CloseActionsPanel() => Call();

        public void ReleaseHotkey() => Call();
        public void RemoveTrayIcon() => Call();
        public void StopWatchers() => Call();
        public void StopWorkers() => Call();
        public void DropBlock() => Call();
        public void ReleaseBackdrop() => Call();
        public void CloseOwnerWindow() => Call();
        public void DisposeCore() => Call();
        public void ShutdownLog() => Call();
        public void Exit() => Call();
    }

    [Fact]
    public void QuitWithSettingsOpenFreesTheCoreBeforeLogShutdown()
    {
        var quit = new RecordingQuit();
        Assert.Equal(0, Shutdown.Run(quit));
        Assert.Equal(
            ["StopFiles", "CloseWindows", "StopKeyWatcher", "StopClipboard", "ReleaseCommandHotkeys", "CloseActionsPanel", "ReleaseHotkey", "RemoveTrayIcon", "StopWatchers", "StopWorkers", "DropBlock", "ReleaseBackdrop", "CloseOwnerWindow", "DisposeCore", "ShutdownLog", "Exit"],
            quit.Calls);
        Assert.True(quit.Calls.IndexOf("DisposeCore") < quit.Calls.IndexOf("ShutdownLog"));

        // A step that throws does not stop the ones after it.
        var failing = new RecordingQuit { Throws = "StopWatchers" };
        Assert.Equal(1, Shutdown.Run(failing));
        Assert.Equal(16, failing.Calls.Count);
        Assert.Equal("Exit", failing.Calls[^1]);
    }

    [Fact]
    public void QuitStopsWatchersBeforeTheCore()
    {
        var quit = new RecordingQuit();
        _ = Shutdown.Run(quit);
        var core = quit.Calls.IndexOf("DisposeCore");
        Assert.True(quit.Calls.IndexOf("StopKeyWatcher") < core);
        Assert.True(quit.Calls.IndexOf("StopClipboard") < core);
        Assert.True(quit.Calls.IndexOf("StopWatchers") < core);
    }

    [Fact]
    public void CoreStartFailureShowsTheMessageAndKeepsRunning()
    {
        using var scratch = new Scratch("core-start");
        // The data folder is a file, so the core cannot create its database there.
        var data = Path.Combine(scratch.Path, "data");
        File.WriteAllText(data, "not a folder");
        var start = CoreStart.Open(data, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Core);
        Assert.False(start.StartsCatalog);
        Assert.NotNull(start.Error);
        Assert.StartsWith("Flash could not start: ", start.Error, StringComparison.Ordinal);

        // The default shortcut is still registered, so the panel can show why.
        var registrar = new FakeRegistrar();
        var hotkey = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Registered, hotkey.Apply(CoreStart.HotkeySetting(start.Core)));
        Assert.Equal("Alt+Space", hotkey.Registered?.Display);

        var model = new AppModel { StartError = start.Error };
        Assert.Equal(new StatusLine(start.Error!, StatusTone.Danger), model.Current);
    }

    [Fact]
    public void AnotherFlashCountsOnlyInThisSession()
    {
        FlashProcess[] processes =
        [
            new(100, 1), // this process
            new(200, 1), // another Flash in this session
            new(300, 2), // another user's Flash
            new(400, null), // a process whose session could not be read
        ];
        Assert.Equal(1, FlashInstances.OthersInSession(processes, ownPid: 100, session: 1));
        Assert.Equal(0, FlashInstances.OthersInSession(processes.Where(p => p.Pid != 200), ownPid: 100, session: 1));
        Assert.Equal(1, FlashInstances.OthersInSession(processes, ownPid: 100, session: 2));
    }

    [Fact]
    public void SecondInstanceOnAnotherFolderNamesTheOtherFlash()
    {
        var registrar = new FakeRegistrar();
        registrar.Errors.Enqueue(HotKeyCenter.ErrorHotkeyAlreadyRegistered);
        var hotkey = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Taken, hotkey.Apply("\"alt+Space\""));
        Assert.Equal("Another Flash is already running with this shortcut.", FlashInstances.TakenStatus(hotkey.StatusText!, othersInSession: 1));
        Assert.Equal("Alt+Space is used by another app. Choose another shortcut.", FlashInstances.TakenStatus(hotkey.StatusText!, othersInSession: 0));
    }

    [Fact]
    public void KnownHolderMatchesByAumidPrefixOrName()
    {
        var holder = new KnownHolder("x", "X Launcher", ["Vendor.XLauncher_"], "X Launcher", ["alt+Space"]);
        Assert.True(holder.Matches("vendor.xlauncher_abc!App", "Something else"));
        Assert.True(holder.Matches("{guid}\\x.exe", "X Launcher 2"));
        Assert.False(holder.Matches("Other.App_abc!App", "Not X"));

        var run = KnownHolders.Table.Single(h => h.Entry == "powertoys-run");
        Assert.True(run.Matches("{6D809377-6AF0-444B-8957-A3773F02200E}\\PowerToys\\PowerToys.exe", "PowerToys (Preview)"));
        Assert.False(run.Matches("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint"));
    }

    [Fact]
    public void KnownHolderNoteIsShownOncePerAppAndCombo()
    {
        var store = new MemoryStore();
        var altSpace = Combo.Parse("alt+Space")!;
        (string, string)[] installed = [("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint"), ("{guid}\\PowerToys.exe", "PowerToys")];

        var note = KnownHolders.Note(altSpace, installed, store);
        Assert.NotNull(note);
        Assert.Equal("PowerToys Run also uses Alt+Space. Choose another shortcut in one of them.", note.Text);
        // Asked again before it was shown: still there.
        Assert.Equal(note, KnownHolders.Note(altSpace, installed, store));

        KnownHolders.MarkShown(note, store);
        Assert.Null(KnownHolders.Note(altSpace, installed, store));

        // Another combo no holder uses by default has no note; without the app there is none either.
        Assert.Null(KnownHolders.Note(Combo.Parse("ctrl+Space")!, installed, new MemoryStore()));
        Assert.Null(KnownHolders.Note(altSpace, [("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint")], new MemoryStore()));
    }

    [Fact]
    public void UiStateFallsBackToMemoryWhenUnwritable()
    {
        using var scratch = new Scratch("ui-state");
        // The cache folder is a file, so ui-state.json can never be written beneath it.
        var blocked = Path.Combine(scratch.Path, "cache");
        File.WriteAllText(blocked, "not a folder");
        var store = new JsonFileStore(Path.Combine(blocked, "ui-state.json"));
        store.Set("knownHotkeyNote.x", "shown");
        Assert.True(store.MemoryOnly);
        Assert.Equal("shown", store.Get("knownHotkeyNote.x"));

        // A writable folder keeps the value across a new store on the same file.
        var good = Path.Combine(scratch.Path, "ok", "ui-state.json");
        new JsonFileStore(good).Set("a", "b");
        Assert.Equal("b", new JsonFileStore(good).Get("a"));
    }

    [Fact]
    public void ReadOnlyStoreReadsTheFileAndNeverWritesIt()
    {
        using var scratch = new Scratch("app-state");
        var path = Path.Combine(scratch.Path, "app-state.json");
        new JsonFileStore(path).Set("welcomeDone", "1");
        var before = File.ReadAllText(path);

        var store = new JsonFileStore(path, writes: false);
        Assert.Equal("1", store.Get("welcomeDone"));
        store.Set("lastSeenVersion", "9.9.9");
        Assert.Equal("9.9.9", store.Get("lastSeenVersion"));
        Assert.False(store.MemoryOnly);
        Assert.Equal(before, File.ReadAllText(path));

        // Without a file it starts empty and still writes nothing.
        var missing = Path.Combine(scratch.Path, "none", "app-state.json");
        new JsonFileStore(missing, writes: false).Set("welcomeDone", "1");
        Assert.False(File.Exists(missing));
    }

    // Command and action lists come from the core: which commands exist, their titles, a row's entries,
    // their words and shortcuts, and what the footer says. The app may hold exactly: one map keyed by
    // record kind (the kind labels), the system symbols keyed by the icon keys the core sends, the decode
    // of the core's action kinds and of the names it returns (Flash's own commands and the system commands,
    // whose route table also holds their failure texts), and the settings page list. So no other file names
    // an action kind, holds kind labels, or spells a command's title, a command's id or a row's words.
    [Fact]
    public void NoAppSideCommandOrActionList()
    {
        var labels = new[] { "\"Application\"", "\"File\"", "\"Command\"", "\"Clipboard\"", "\"Snippet\"", "\"Calculator\"", "\"Quicklink\"", "\"Folder\"" };
        var problems = new List<string>();
        var labelFiles = new List<string>();
        foreach (var file in SourceFiles())
        {
            var name = Path.GetFileName(file);
            var text = File.ReadAllText(file);
            if (labels.Count(l => text.Contains(l, StringComparison.Ordinal)) >= 3)
            {
                labelFiles.Add(name);
            }
            // An automation id such as "flash.settings" names an element for the tests, not a command, and a
            // cref names a member.
            var scanned = name.EndsWith(".xaml", StringComparison.Ordinal) ? XamlAutomationId().Replace(text, "") : text;
            var lines = Cref().Replace(scanned, "").Split('\n');
            for (var i = 0; i < lines.Length; i++)
            {
                foreach (Match m in ActionKind().Matches(lines[i]))
                {
                    if (m.Groups[1].Value is not ("OpenApp" or "None") && name != "ActionExecutor.cs")
                    {
                        problems.Add($"{name}:{i + 1}: names FlashActionKind.{m.Groups[1].Value}");
                    }
                }
                foreach (Match m in CommandTitle().Matches(lines[i]))
                {
                    // The clipboard scope's own header reads like the command that opens it, and the settings
                    // window's own title like the command that opens it.
                    if (name != "SystemCommandRunner.cs" && !(name == "ClipboardScope.cs" && m.Value == "\"Clipboard History\"")
                        && !(name == "SettingsWindow.xaml" && m.Value == "\"Flash Settings\""))
                    {
                        problems.Add($"{name}:{i + 1}: spells the command title {m.Value}");
                    }
                }
                foreach (Match m in CommandId().Matches(lines[i]))
                {
                    // The system symbols are keyed by the icon keys the core sends, which are the commands' ids.
                    if (name != "RowGlyphs.cs")
                    {
                        problems.Add($"{name}:{i + 1}: spells the command id {m.Value}");
                    }
                }
                foreach (Match m in RowWords().Matches(lines[i]))
                {
                    problems.Add($"{name}:{i + 1}: spells the row words {m.Value}");
                }
                foreach (Match m in SharedWords().Matches(lines[i]))
                {
                    // Symbol names and the Delete key's name, not a row's words.
                    if (name is not ("RowGlyphs.cs" or "SymbolNames.cs" or "SettingsPages.cs" or "Combo.cs" or "ComboRules.cs" or "KeyCodes.cs" or "SnippetsPage.xaml.cs"))
                    {
                        problems.Add($"{name}:{i + 1}: spells the row word {m.Value}");
                    }
                }
            }
        }
        Assert.Empty(problems);
        Assert.Equal(["KindLabels.cs"], labelFiles);
    }

    // The core's command titles, as whole string literals ("Quit Flash" is also the tray menu's own item).
    [GeneratedRegex("\"(Lock|Sleep|Empty Recycle Bin|Empty Trash|Clipboard History|Restart|Shut Down|Sign Out|Log Out|Start Screen Saver|Turn Off Display|Sleep Displays|Eject All Disks|Flash Settings|What's New|Reload Apps)\"")]
    private static partial Regex CommandTitle();

    // The core's command ids and item keys of commands.
    [GeneratedRegex("\"(commands:|(system|flash|clipboard)\\.(lock|sleep|empty_trash|history|restart|shut_down|log_out|screen_saver|sleep_displays|eject_all|settings|whats_new|quit|reload_apps)\")")]
    private static partial Regex CommandId();

    // A row's entries and the footer's words, which the core sends ("Open Settings" is also the welcome
    // window's own button, so only the footer's other words are listed; "Paste to" is the front-app form).
    [GeneratedRegex("\"(Pin|Unpin|Remove from Suggestions|Add Alias…|Set Hotkey…|Copy Name|Move Up|Move Down|Show Release Notes|Dismiss|Open Application|Run Command|Run|Open|Open Link|Copy Answer|Paste Snippet|Copy|Show in File Explorer|Show in Finder|Open Clipboard History)\"|Paste to ")]
    private static partial Regex RowWords();

    // Words a row's entries share with symbol names and key names.
    [GeneratedRegex("\"(Paste|Delete)\"")]
    private static partial Regex SharedWords();

    [GeneratedRegex(@"cref=""[^""]*""")]
    private static partial Regex Cref();

    private static IEnumerable<string> SourceFiles([CallerFilePath] string self = "")
    {
        var root = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, ".."));
        return new[] { "Flash.Kit", "Flash.App" }
            .SelectMany(project => new[] { "*.cs", "*.xaml" }.SelectMany(pattern => Directory.EnumerateFiles(Path.Combine(root, project), pattern, SearchOption.AllDirectories)))
            .Where(f => !f.Contains($"{Path.DirectorySeparatorChar}bin{Path.DirectorySeparatorChar}", StringComparison.Ordinal)
                && !f.Contains($"{Path.DirectorySeparatorChar}obj{Path.DirectorySeparatorChar}", StringComparison.Ordinal));
    }

    [GeneratedRegex(@"AutomationProperties\.AutomationId=""[^""]*""")]
    private static partial Regex XamlAutomationId();

    [GeneratedRegex(@"FlashActionKind\.(\w+)")]
    private static partial Regex ActionKind();
}
