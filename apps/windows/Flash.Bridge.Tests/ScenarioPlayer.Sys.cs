using Flash.Core;

namespace Flash.Bridge.Tests;

internal sealed unsafe partial class ScenarioPlayer
{
    private static readonly string[] _scopeNames = ["root", "clipboard", "files", "plugin", "processes", "audio_output", "audio_input", "timers", "text", "open_windows", "menu_items", "translate", "define", "calculator", "projects", "obsidian"];
    private static readonly string[] _recordNames = ["app", "file", "command", "clip", "snippet", "calc", "quicklink", "dir", "plugin", "plugin_item", "script", "settings_pane", "apple_shortcut", "process", "audio_device", "timer", "text_action", "color", "generator", "window", "menu_item", "lookup", "project", "note"];

    private static uint ScopeNumber(string name) => name switch
    {
        "contacts" => 41u,
        "reminders" => 42u,
        "reminder_add" => 43u,
        "app_notes" => 44u,
        "app_note_create" => 45u,
        "emoji" => 46u,
        "downloads" => 47u,
        "recent_files" => 48u,
        "flash_notes" => 49u,
        "flash_tasks" => 50u,
        "folder_browse" => 51u,
        "large_files" => 52u,
        "git_repos" => 53u,
        "ssh_hosts" => 54u,
        "dev_tester" => 55u,
        _ => (uint)Math.Max(0, Array.IndexOf(_scopeNames, name)),
    };

    private static string RecordKindName(ushort kind) => kind switch
    {
        44 => "contact",
        45 => "reminder",
        46 => "app_note",
        47 => "emoji",
        48 => "bang",
        49 => "flash_note",
        50 => "flash_task",
        51 => "git_repo",
        52 => "ssh_host",
        53 => "dev_tester",
        _ => kind < _recordNames.Length ? _recordNames[kind] : $"unknown_{kind}",
    };

    private static readonly Dictionary<FlashActionKind, string> _actionNames = new()
    {
        [FlashActionKind.None] = "none",
        [FlashActionKind.OpenApp] = "open_app",
        [FlashActionKind.OpenFile] = "open_file",
        [FlashActionKind.OpenUrl] = "open_url",
        [FlashActionKind.CopyText] = "copy_text",
        [FlashActionKind.PasteText] = "paste_text",
        [FlashActionKind.System] = "system",
        [FlashActionKind.ShowList] = "show_list",
        [FlashActionKind.PasteClip] = "paste_clip",
        [FlashActionKind.PasteCalcResult] = "paste_calc_result",
        [FlashActionKind.RevealFile] = "reveal_file",
        [FlashActionKind.FlashCommand] = "flash_command",
        [FlashActionKind.CopyClip] = "copy_clip",
        [FlashActionKind.SearchList] = "search_list",
        [FlashActionKind.OpenPlugin] = "open_plugin",
        [FlashActionKind.SetQuery] = "set_query",
        [FlashActionKind.Pending] = "pending",
        [FlashActionKind.ShowMessage] = "show_message",
        [FlashActionKind.CopyImage] = "copy_image",
        [FlashActionKind.CopyFile] = "copy_file",
        [FlashActionKind.PasteClipPlain] = "paste_clip_plain",
        [FlashActionKind.RunProgram] = "run_program",
        [FlashActionKind.QuitProcess] = "quit_process",
        [FlashActionKind.ForceQuitProcess] = "force_quit_process",
        [FlashActionKind.SetAudioDevice] = "set_audio_device",
        [FlashActionKind.TimersChanged] = "timers_changed",
        [FlashActionKind.Window] = "window",
        [FlashActionKind.WindowLayout] = "window_layout",
        [FlashActionKind.CopyConcealed] = "copy_concealed",
        [FlashActionKind.PickColor] = "pick_color",
        [FlashActionKind.PasteResult] = "paste_result",
        [FlashActionKind.FocusWindow] = "focus_window",
        [FlashActionKind.PasteSnippet] = "paste_snippet",
        [FlashActionKind.CopySnippet] = "copy_snippet",
        [FlashActionKind.PressMenuItem] = "press_menu_item",
        [FlashActionKind.ShowDefinition] = "show_definition",
        [FlashActionKind.OpenInApp] = "open_in_app",
        [FlashActionKind.CompleteReminder] = "complete_reminder",
        [FlashActionKind.ReopenReminder] = "reopen_reminder",
        [FlashActionKind.AddReminder] = "add_reminder",
        [FlashActionKind.ShowAppNote] = "show_app_note",
        [FlashActionKind.CreateAppNote] = "create_app_note",
        [FlashActionKind.CleanKeyboard] = "clean_keyboard",
        [FlashActionKind.OpenFlashNotesWindow] = "open_flash_notes_window",
        [FlashActionKind.QuickAddFlashTask] = "quick_add_flash_task",
    };

    private static (ulong Flags, ulong Flags2) StartFlags(Dictionary<string, object?> step)
    {
        var flags = (step.GetValueOrDefault("fallbacks") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_FALLBACKS : 0UL)
            | (step.GetValueOrDefault("seed_web_searches") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES : 0UL)
            | (step.GetValueOrDefault("app_actions") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_APP_ACTIONS : 0UL)
            | (step.GetValueOrDefault("file_actions") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_FILE_ACTIONS : 0UL)
            | (step.GetValueOrDefault("clip_actions") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_CLIP_ACTIONS : 0UL)
            | (step.GetValueOrDefault("media_commands") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_MEDIA_COMMANDS : 0UL)
            | (step.GetValueOrDefault("app_commands") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_APP_COMMANDS : 0UL)
            | (step.GetValueOrDefault("hidden_files_command") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND : 0UL)
            | (step.GetValueOrDefault("dark_mode_command") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_DARK_MODE_COMMAND : 0UL)
            | (step.GetValueOrDefault("settings_panes") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_SETTINGS_PANES : 0UL)
            | (step.GetValueOrDefault("processes") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_PROCESSES : 0UL)
            | (step.GetValueOrDefault("audio_devices") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_AUDIO_DEVICES : 0UL)
            | (step.GetValueOrDefault("timers") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_TIMERS : 0UL)
            | (step.GetValueOrDefault("selected_text") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_SELECTED_TEXT : 0UL)
            | (step.GetValueOrDefault("windows") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_WINDOWS : 0UL)
            | (step.GetValueOrDefault("window_layouts") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_WINDOW_LAYOUTS : 0UL)
            | (step.GetValueOrDefault("row_controls") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_ROW_CONTROLS : 0UL)
            | (step.GetValueOrDefault("dev_tools") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_DEV_TOOLS : 0UL)
            | (step.GetValueOrDefault("color_picker") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_COLOR_PICKER : 0UL)
            | (step.GetValueOrDefault("open_windows") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_OPEN_WINDOWS : 0UL)
            | (step.GetValueOrDefault("tertiary_key") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_TERTIARY_KEY : 0UL)
            | (step.GetValueOrDefault("snippet_templates") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES : 0UL)
            | (step.GetValueOrDefault("menu_items") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_MENU_ITEMS : 0UL)
            | (step.GetValueOrDefault("link_entries") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_LINK_ENTRIES : 0UL)
            | (step.GetValueOrDefault("lookups") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_LOOKUPS : 0UL)
            | (step.GetValueOrDefault("calc_history") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_CALC_HISTORY : 0UL)
            | (step.GetValueOrDefault("integrations") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_INTEGRATIONS : 0UL)
            | (step.GetValueOrDefault("contacts") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG_CONTACTS : 0UL);
        var flags2 = (step.GetValueOrDefault("reminders") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_REMINDERS : 0UL)
            | (step.GetValueOrDefault("app_notes") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTES : 0UL)
            | (step.GetValueOrDefault("app_note_create") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_APP_NOTE_CREATE : 0UL)
            | (step.GetValueOrDefault("emoji") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_EMOJI : 0UL)
            | (step.GetValueOrDefault("small_wins") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_SMALL_WINS : 0UL)
            | (step.GetValueOrDefault("notes") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_NOTES : 0UL)
            | (step.GetValueOrDefault("pack16_a") as bool? == true ? Flash.Core.Native.NativeMethods.FLASH_CONFIG_FLAG2_PACK16_A : 0UL);
        return (flags, flags2);
    }

    private void CheckAction(Dictionary<string, object?> e, FlashAction a)
    {
        if (e.GetValueOrDefault("arg_as") is string name)
        {
            _bound[name] = new TextBound(a.Argument);
        }

        if (e.GetValueOrDefault("action") is not Dictionary<string, object?> w)
        {
            return;
        }

        Eq("action kind", _actionNames[a.Kind], (string)w["kind"]!);
        if (w.GetValueOrDefault("arg") is string arg)
        {
            Eq("action arg", a.Argument, Expand(arg));
        }
    }

    private Pick PickOf(string name) => name switch
    {
        "primary" => Pick.Primary,
        "alternate" => Pick.Alternate,
        "plain_text" => Pick.PlainText,
        "action3" => Pick.Action3,
        "action4" => Pick.Action4,
        "action5" => Pick.Action5,
        "action6" => Pick.Action6,
        "action7" => Pick.Action7,
        "action8" => Pick.Action8,
        _ => throw Fail($"unknown pick {name}"),
    };

    private void SysOp(Dictionary<string, object?> step, Dictionary<string, object?> e, int l)
    {
        var c = CoreOf(l);
        switch ((string)step["op"]!)
        {
            case "open_windows_set":
                {
                    var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
                    var records = new List<OpenWindowRecord>(rows.Count);
                    foreach (var item in rows)
                    {
                        if (item is not List<object?> arr || arr.Count != 5
                            || arr[0] is not string token
                            || arr[1] is not string title
                            || arr[2] is not string appName
                            || arr[3] is not string iconKey
                            || arr[4] is not long flags)
                        {
                            throw Fail("open_windows_set: bad record");
                        }
                        records.Add(new OpenWindowRecord(
                            token,
                            title,
                            appName,
                            iconKey,
                            (OpenWindowFlags)checked((uint)flags)));
                    }
                    CheckStatus(step, Call(() => c.SetOpenWindows(records)));
                    break;
                }
            case "contacts_set":
                {
                    var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
                    var records = new List<ContactRecord>(rows.Count);
                    foreach (var item in rows)
                    {
                        if (item is not List<object?> arr || arr.Count != 7
                            || arr[0] is not string token
                            || arr[1] is not string name
                            || arr[2] is not string org
                            || arr[3] is not string nickname
                            || arr[4] is not string val
                            || arr[5] is not string label
                            || arr[6] is not string kindName)
                        {
                            throw Fail("contacts_set: bad record");
                        }
                        var kind = kindName switch
                        {
                            "email" => ContactValueKind.Email,
                            "phone" => ContactValueKind.Phone,
                            _ => throw Fail($"contacts_set: bad value kind {kindName}"),
                        };
                        records.Add(new ContactRecord(token, name, val, kind, org, nickname, label));
                    }
                    CheckStatus(step, Call(() => c.SetContacts(records)));
                    break;
                }
            case "reminders_set":
                SetReminders(step, c);
                break;
            case "app_notes_set":
                SetAppNotes(step, c);
                break;
            case "menu_items_set":
                {
                    var iconKey = step.GetValueOrDefault("icon_key") as string ?? "";
                    var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
                    var records = new List<MenuItemRecord>(rows.Count);
                    foreach (var item in rows)
                    {
                        if (item is not List<object?> arr || arr.Count != 5
                            || arr[0] is not string token
                            || arr[1] is not string title
                            || arr[3] is not string shortcut
                            || arr[4] is not long flags)
                        {
                            throw Fail("menu_items_set: bad record");
                        }
                        uint? parent;
                        if (arr[2] is null)
                        {
                            parent = null;
                        }
                        else if (arr[2] is long p)
                        {
                            parent = checked((uint)p);
                        }
                        else
                        {
                            throw Fail("menu_items_set: bad parent");
                        }
                        records.Add(new MenuItemRecord(
                            token,
                            title,
                            shortcut,
                            parent,
                            (MenuItemFlags)checked((uint)flags)));
                    }
                    CheckStatus(step, Call(() => c.SetMenuItems(iconKey, records)));
                    break;
                }
            case "lookup_answer":
                {
                    var kind = (step.GetValueOrDefault("kind") as string) switch
                    {
                        "translate" => LookupKind.Translate,
                        "define" => LookupKind.Define,
                        var other => throw Fail($"lookup_answer: unknown kind {other}"),
                    };
                    var status = (step.GetValueOrDefault("status") as string) switch
                    {
                        "ok" => LookupStatus.Ok,
                        "no_result" => LookupStatus.NoResult,
                        "not_installed" => LookupStatus.NotInstalled,
                        "unsupported" => LookupStatus.Unsupported,
                        "same_language" => LookupStatus.SameLanguage,
                        "undetected" => LookupStatus.Undetected,
                        "too_long" => LookupStatus.TooLong,
                        "failed" => LookupStatus.Failed,
                        var other => throw Fail($"lookup_answer: unknown status {other}"),
                    };
                    var answer = new LookupAnswer(
                        kind,
                        status,
                        step.GetValueOrDefault("source") as string ?? "",
                        step.GetValueOrDefault("result") as string ?? "",
                        step.GetValueOrDefault("term") as string ?? "",
                        step.GetValueOrDefault("from_name") as string ?? "",
                        step.GetValueOrDefault("to_name") as string ?? "");
                    CheckStatus(step, Call(() => c.LookupAnswer(answer)));
                    break;
                }
            case "lookup_clear":
                {
                    CheckStatus(step, Call(() => c.ClearLookups()));
                    break;
                }
            case "processes_set":
                {
                    var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
                    var records = new List<ProcessRecord>(rows.Count);
                    foreach (var item in rows)
                    {
                        if (item is not List<object?> arr || arr.Count != 5
                            || arr[0] is not long pid
                            || arr[1] is not long startUs
                            || arr[2] is not string name
                            || arr[3] is not List<object?> portsList
                            || arr[4] is not long footprint)
                        {
                            throw Fail("processes_set: bad record");
                        }
                        var ports = new ushort[portsList.Count];
                        for (var i = 0; i < portsList.Count; i++)
                        {
                            ports[i] = checked((ushort)(long)portsList[i]!);
                        }
                        records.Add(new ProcessRecord(
                            checked((uint)pid),
                            checked((ulong)startUs),
                            checked((ulong)footprint),
                            name,
                            "",
                            ports));
                    }
                    CheckStatus(step, Call(() => c.SetProcesses(records)));
                    break;
                }

            case "audio_devices_set":
                {
                    var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
                    var records = new List<AudioDeviceRecord>(rows.Count);
                    foreach (var item in rows)
                    {
                        if (item is not List<object?> arr || arr.Count != 5
                            || arr[0] is not string uid
                            || arr[1] is not string name
                            || arr[2] is not long directions
                            || arr[3] is not long transport
                            || arr[4] is not long flags)
                        {
                            throw Fail("audio_devices_set: bad record");
                        }
                        records.Add(new AudioDeviceRecord(
                            uid,
                            name,
                            (AudioDirections)checked((uint)directions),
                            (AudioTransport)checked((uint)transport),
                            (AudioDeviceFlags)checked((uint)flags)));
                    }
                    CheckStatus(step, Call(() => c.SetAudioDevices(records)));
                    break;
                }

            case "timer_list":
                {
                    IReadOnlyList<TimerRecord> list = [];
                    var status = Call(() => list = c.TimerList());
                    CheckStatus(step, status);
                    if (status == "ok" && e.GetValueOrDefault("timers") is List<object?> want)
                    {
                        var got = list;
                        Eq("timers count", got.Count, want.Count);
                        for (var i = 0; i < want.Count; i++)
                        {
                            if (want[i] is not List<object?> w || w.Count != 3
                                || w[0] is not long kind
                                || w[1] is not long state
                                || w[2] is not string shortText)
                            {
                                throw Fail("timer_list: bad expect");
                            }
                            Eq($"timer[{i}].kind", (long)(uint)got[i].Kind, kind);
                            Eq($"timer[{i}].state", (long)(uint)got[i].State, state);
                            Eq($"timer[{i}].short_text", got[i].ShortText, shortText);
                        }
                    }
                    break;
                }

            case "snippet_render":
                {
                    var text = Str(step.GetValueOrDefault("text"));
                    var utcOffset = (int)(step.GetValueOrDefault("utc_offset_s") as long? ?? 0);
                    var unrecorded = step.GetValueOrDefault("unrecorded") as bool? ?? false;
                    var words = "";
                    if (step.GetValueOrDefault("words") is string fixture && fixture != "builtin")
                    {
                        var path = System.IO.Path.Combine(Loader.Directory, "fixtures", fixture);
                        words = System.IO.File.ReadAllText(path).Replace("\r\n", "\n").TrimEnd('\n');
                    }

                    var req = new SnippetRenderRequest(utcOffset, unrecorded, words);
                    RenderedSnippet rendered = default;
                    var status = Call(() => rendered = c.RenderSnippet(text, req));
                    CheckStatus(step, status);
                    if (status == "ok")
                    {
                        if (e.GetValueOrDefault("text") is string wantText)
                        {
                            Eq("text", rendered.Text, Expand(wantText));
                        }

                        if (e.GetValueOrDefault("cursor_at") is long wantCursor)
                        {
                            Eq("cursor_at", (long)rendered.CursorAt, wantCursor);
                        }

                        if (e.GetValueOrDefault("mode") is string wantMode)
                        {
                            Eq("mode", rendered.Mode == ExpandMode.Paste ? "paste" : "type", wantMode);
                        }
                    }

                    break;
                }

            case "timer_edit":
                {
                    var id = checked((ulong)Id(step.GetValueOrDefault("id")));
                    var editName = step.GetValueOrDefault("edit") as string ?? "";
                    var edit = editName switch
                    {
                        "pause" => TimerEdit.Pause,
                        "resume" => TimerEdit.Resume,
                        "stop" => TimerEdit.Stop,
                        "skip" => TimerEdit.Skip,
                        _ => throw Fail($"timer_edit: unknown edit {editName}"),
                    };
                    CheckStatus(step, Call(() => c.EditTimer(id, edit)));
                    break;
                }

            default:
                throw Fail($"unknown sys op {step["op"]}");
        }
    }

    private void SetReminders(Dictionary<string, object?> step, Core.Core c)
    {
        if (step.GetValueOrDefault("today") is not long today
            || step.GetValueOrDefault("now_minute") is not long nowMinute)
        {
            throw Fail("reminders_set: missing today or now_minute");
        }
        var defaultList = Str(step.GetValueOrDefault("default_list") ?? "");
        var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
        var records = new List<ReminderRecord>(rows.Count);
        foreach (var item in rows)
        {
            if (item is not List<object?> arr || arr.Count != 6
                || arr[0] is not string token
                || arr[1] is not string title
                || arr[2] is not string listName
                || arr[5] is not bool completed)
            {
                throw Fail("reminders_set: bad record");
            }
            int? dueDay = arr[3] switch
            {
                null => null,
                long d => checked((int)d),
                _ => throw Fail("reminders_set: bad due day"),
            };
            ushort? dueMinute = arr[4] switch
            {
                null => null,
                long m => checked((ushort)m),
                _ => throw Fail("reminders_set: bad due minute"),
            };
            records.Add(new ReminderRecord(token, title, listName, dueDay, dueMinute, completed));
        }
        var feed = new ReminderFeed(
            checked((int)today),
            checked((uint)nowMinute),
            defaultList,
            records);
        CheckStatus(step, Call(() => c.SetReminders(feed)));
    }

    private void SetAppNotes(Dictionary<string, object?> step, Core.Core c)
    {
        if (step.GetValueOrDefault("today") is not long today
            || step.GetValueOrDefault("now_minute") is not long nowMinute)
        {
            throw Fail("app_notes_set: missing today or now_minute");
        }
        var defaultFolder = Str(step.GetValueOrDefault("default_folder") ?? "");
        var rows = step.GetValueOrDefault("records") as List<object?> ?? [];
        var records = new List<AppNoteRecord>(rows.Count);
        foreach (var item in rows)
        {
            if (item is not List<object?> arr || arr.Count != 6
                || arr[0] is not string token
                || arr[1] is not string title
                || arr[2] is not string folder
                || arr[5] is not bool locked)
            {
                throw Fail("app_notes_set: bad record");
            }
            int? day = arr[3] switch
            {
                null => null,
                long d => checked((int)d),
                _ => throw Fail("app_notes_set: bad day"),
            };
            ushort? minute = arr[4] switch
            {
                null => null,
                long m => checked((ushort)m),
                _ => throw Fail("app_notes_set: bad minute"),
            };
            records.Add(new AppNoteRecord(token, title, folder, day, minute, locked));
        }
        var feed = new AppNoteFeed(
            checked((int)today),
            checked((uint)nowMinute),
            defaultFolder,
            records);
        CheckStatus(step, Call(() => c.SetAppNotes(feed)));
    }

    private void OpAccountGet(Dictionary<string, object?> step, Dictionary<string, object?> e, int l)
    {
        AccountRecord? rec = null;
        var st = Call(() => rec = CoreOf(l).Account());
        CheckStatus(step, st);
        if (st != "ok" || rec is null)
        {
            return;
        }

        if (e.GetValueOrDefault("account_state") is string wantState)
        {
            Eq("account_state", AccountStateName(rec.State), wantState);
        }

        if (e.GetValueOrDefault("account_reason") is string wantReason)
        {
            Eq("account_reason", AccountReasonName(rec.Reason), wantReason);
        }

        if (e.GetValueOrDefault("account_flags") is List<object?> wantFlags)
        {
            Eq(
                "account_flags",
                string.Join(",", AccountFlagNames(rec.Flags)),
                string.Join(",", wantFlags.Cast<string>()));
        }

        if (e.GetValueOrDefault("missing") is List<object?> missing)
        {
            foreach (var p in missing.Cast<string>())
            {
                var full = PathOf(p);
                if (File.Exists(full) || Directory.Exists(full))
                {
                    throw Fail($"expected {full} to be missing");
                }
            }
        }
    }

    private void OpAccountSignOut(Dictionary<string, object?> step, Dictionary<string, object?> e, int l)
    {
        var before = _hostServices[l].CallCount;
        var st = Call(() => CoreOf(l).SignOut());
        CheckStatus(step, st);
        if (e.GetValueOrDefault("host_calls") is long wantCalls)
        {
            Eq("host_calls", (long)(_hostServices[l].CallCount - before), wantCalls);
        }
    }

    private static string AccountStateName(AccountState state) => state switch
    {
        AccountState.SignedOut => "signed_out",
        AccountState.Starting => "starting",
        AccountState.AwaitingApproval => "awaiting_approval",
        AccountState.SignedIn => "signed_in",
        AccountState.SigningOut => "signing_out",
        _ => "unknown",
    };

    private static string AccountReasonName(AccountReason reason) => reason switch
    {
        AccountReason.None => "none",
        AccountReason.Offline => "offline",
        AccountReason.Proxy => "proxy",
        AccountReason.ProxyAutoUnsupported => "proxy_auto_unsupported",
        AccountReason.Tls => "tls",
        AccountReason.Declined => "declined",
        AccountReason.CodeExpired => "code_expired",
        AccountReason.SessionEnded => "session_ended",
        AccountReason.SecretStore => "secret_store",
        AccountReason.Server => "server",
        AccountReason.RateLimited => "rate_limited",
        AccountReason.SignOutUnreached => "sign_out_unreached",
        _ => "unknown",
    };

    private static List<string> AccountFlagNames(AccountFlags flags)
    {
        (AccountFlags Bit, string Name)[] table =
        [
            (AccountFlags.Server, "server"),
            (AccountFlags.DevelopmentServer, "development_server"),
            (AccountFlags.Stale, "stale"),
            (AccountFlags.TwoFactor, "two_factor"),
            (AccountFlags.DeletionPending, "deletion_pending"),
            (AccountFlags.RecoveryWaiting, "recovery_waiting"),
            (AccountFlags.RecoveryDue, "recovery_due"),
            (AccountFlags.EmailChangeOpen, "email_change_open"),
        ];
        return table.Where(x => flags.HasFlag(x.Bit)).Select(x => x.Name).ToList();
    }
}

internal sealed class ScenarioHostServices : ICoreHostServices
{
    private readonly object _gate = new();
    private readonly Dictionary<string, byte[]> _secrets = new(StringComparer.Ordinal);
    private int _calls;

    internal int CallCount
    {
        get
        {
            lock (_gate)
            {
                return _calls;
            }
        }
    }

    internal void Put(string key, byte[] value)
    {
        lock (_gate)
        {
            _secrets[key] = value;
        }
    }

    public byte[]? ReadSecret(string key)
    {
        lock (_gate)
        {
            _calls++;
            return _secrets.TryGetValue(key, out var val) ? val : null;
        }
    }

    public void WriteSecret(string key, ReadOnlySpan<byte> value)
    {
        lock (_gate)
        {
            _calls++;
            _secrets[key] = value.ToArray();
        }
    }

    public void DeleteSecret(string key)
    {
        lock (_gate)
        {
            _calls++;
            _secrets.Remove(key);
        }
    }

    public string ReadProxySettings()
    {
        lock (_gate)
        {
            _calls++;
            return string.Empty;
        }
    }
}
