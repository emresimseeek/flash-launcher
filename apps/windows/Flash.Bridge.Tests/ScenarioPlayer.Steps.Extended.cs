using System.Text;
using Flash.Core;

namespace Flash.Bridge.Tests;

internal sealed unsafe partial class ScenarioPlayer
{
    private void RunExtended(string op, Dictionary<string, object?> step, int l, Dictionary<string, object?> e, long? rep)
    {
        switch (op)
        {
            case "index_roots":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<IndexRoot> list = [];
                    CheckStatus(step, Call(() => list = c.GetIndexRoots()));
                    if (e.GetValueOrDefault("roots") is List<object?> roots)
                    {
                        string[] names = ["unread", "read", "unreachable", "missing", "blocked", "expired"];
                        var want = roots.Select(p => (List<object?>)p!).ToList();
                        foreach (var pair in want.Where(p => !names.Contains((string)p[1]!)))
                        {
                            throw Fail($"unknown root state {pair[1]}");
                        }

                        EqList(
                            "index roots",
                            list.Select(r => $"{r.Path}={((uint)r.State < names.Length ? names[(int)r.State] : "unread")}"),
                            want.Select(p => $"{Expand((string)p[0]!, rep)}={(string)p[1]!}"));
                    }

                    break;
                }

            case "row_action_shortcuts":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<RowShortcut> list = [];
                    CheckStatus(step, Call(() => list = c.RowActionShortcuts()));
                    if (list.Any(x => x.Combo.Length == 0 || !(x.Shortcut.Primary || x.Shortcut.Shift || x.Shortcut.Alt || x.Shortcut.Control)))
                    {
                        throw Fail("a row-action shortcut is bare or has no combo");
                    }

                    var got = list.Select(x => ShortcutNumbers(x.Shortcut)).ToList();
                    foreach (var w in e.GetValueOrDefault("shortcuts") as List<object?> ?? [])
                    {
                        var want = string.Join(",", ((List<object?>)w!).Select(x => (long)x!));
                        if (!got.Contains(want))
                        {
                            throw Fail($"shortcut {want} missing from {string.Join(" ", got)}");
                        }
                    }

                    break;
                }

            case "fallback_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<FallbackEntry> list = [];
                    CheckStatus(step, Call(() => list = c.FallbackList()));
                    if (e.GetValueOrDefault("fallback_entries") is List<object?> want)
                    {
                        EqList("fallback entries", list.Select(x => x.ItemKey), want.Select(p => (string)((List<object?>)p!)[0]!));
                        EqList("fallback hidden", list.Select(x => x.Hidden), want.Select(p => (bool)((List<object?>)p!)[1]!));
                    }

                    break;
                }

            case "command_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<CommandEntry> list = [];
                    CheckStatus(step, Call(() => list = c.CommandList()));
                    if (e.GetValueOrDefault("count") is long wantCount)
                    {
                        Eq("command count", (long)list.Count, wantCount);
                    }

                    if (e.GetValueOrDefault("keys") is List<object?> keys)
                    {
                        EqList("command keys", list.Select(x => x.ItemKey), keys.Select(k => (string)k!));
                    }

                    break;
                }

            case "fallback_edit":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    var position = step.GetValueOrDefault("position") is long p ? (uint)p : uint.MaxValue;
                    var edit = (step.GetValueOrDefault("edit") as string) switch
                    {
                        "move" => FallbackEdit.Move,
                        "remove" => FallbackEdit.Remove,
                        "add" => FallbackEdit.Add,
                        var other => throw Fail($"unknown fallback edit {other}"),
                    };
                    CheckStatus(step, Call(() => c.EditFallback(k, edit, position)));
                    break;
                }

            case "pin_set":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    var position = step.GetValueOrDefault("position") is long p ? (uint)p : uint.MaxValue;
                    CheckStatus(step, Call(() => c.SetPin(k, position)));
                    break;
                }

            case "pin_remove":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.RemovePin(k)));
                    break;
                }

            case "pin_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<string> list = [];
                    CheckStatus(step, Call(() => list = c.Pins()));
                    if (e.GetValueOrDefault("keys") is List<object?> keys)
                    {
                        EqList("pins", list, keys.Select(k => Expand((string)k!)));
                    }

                    break;
                }

            case "suggestion_hide":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.HideSuggestion(k)));
                    break;
                }

            case "suggestion_unhide_all":
                {
                    var c = CoreOf(l);
                    CheckStatus(step, Call(c.UnhideAllSuggestions));
                    break;
                }

            case "item_disable":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.DisableItem(k)));
                    break;
                }

            case "item_enable":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.EnableItem(k)));
                    break;
                }

            case "disabled_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<DisabledItem> list = [];
                    CheckStatus(step, Call(() => list = c.DisabledItems()));
                    if (e.GetValueOrDefault("disabled_entries") is List<object?> want)
                    {
                        EqList("disabled keys", list.Select(x => x.ItemKey), want.Select(p => (string)((List<object?>)p!)[0]!));
                        EqList("disabled missing", list.Select(x => x.IsMissing), want.Select(p => (bool)((List<object?>)p!)[1]!));
                    }

                    break;
                }

            case "root_sources":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<RootSource> list = [];
                    CheckStatus(step, Call(() => list = c.RootSources()));
                    if (e.GetValueOrDefault("sources") is List<object?> want)
                    {
                        EqList("source names", list.Select(x => x.Name), want.Select(p => (string)((List<object?>)p!)[0]!));
                        EqList("source titles", list.Select(x => x.Title), want.Select(p => (string)((List<object?>)p!)[1]!));
                        EqList("source off", list.Select(x => x.IsOff), want.Select(p => (bool)((List<object?>)p!)[2]!));
                    }

                    break;
                }

            case "query_history":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<string> list = [];
                    CheckStatus(step, Call(() => list = c.QueryHistory()));
                    if (e.GetValueOrDefault("texts") is List<object?> want)
                    {
                        EqList("texts", list, want.Select(x => (string)x!));
                    }

                    break;
                }

            case "link_parse":
                {
                    var c = CoreOf(l);
                    var url = Str(step["url"], rep);
                    FlashLink? parsed = null;
                    CheckStatus(step, Call(() => parsed = c.ParseLink(url)));
                    if (parsed is not null)
                    {
                        if (e.GetValueOrDefault("kind") is string wantKind)
                        {
                            Eq("kind", parsed.Kind == FlashLinkKind.Item ? "item" : "search", wantKind);
                        }

                        if (e.GetValueOrDefault("scope") is string wantScope)
                        {
                            Eq("scope", parsed.Scope == SearchScope.Files ? "files" : "root", wantScope);
                        }

                        if (e.GetValueOrDefault("text") is string wantText)
                        {
                            Eq("text", parsed.Text, Expand(wantText));
                        }

                        if (e.GetValueOrDefault("item_key") is string wantKey)
                        {
                            Eq("item_key", parsed.ItemKey, Expand(wantKey));
                        }
                    }

                    break;
                }

            case "link_item_block":
                {
                    var c = CoreOf(l);
                    var key = Str(step["item_key"], rep);
                    var linkText = step.ContainsKey("text") ? Str(step["text"], rep) : "";
                    ResultBlock? result = null;
                    CheckStatus(step, Call(() => result = c.LinkItemBlock(key, linkText)));
                    if (result is null)
                    {
                        break;
                    }

                    RBlock block;
                    using (result)
                    {
                        block = CopyWrapperBlock(result);
                    }

                    var parts = new Dictionary<string, object?>();
                    if (e.GetValueOrDefault("titles") is { } titles)
                    {
                        parts["titles"] = titles;
                    }

                    if (e.GetValueOrDefault("count") is { } rowCount)
                    {
                        parts["count"] = rowCount;
                    }

                    if (e.GetValueOrDefault("rows") is { } rows)
                    {
                        parts["rows"] = rows;
                    }

                    CheckBlock(block, parts);
                    _bound["last"] = new QueryBound(l, block.QueryNo, [block]);
                    Bind(step, new QueryBound(l, block.QueryNo, [block]));
                    break;
                }

            case "link_for":
                {
                    var c = CoreOf(l);
                    var key = Str(step["item_key"], rep);
                    var link = "";
                    CheckStatus(step, Call(() => link = c.LinkFor(key)));
                    if (e.GetValueOrDefault("link") is string wantLink)
                    {
                        Eq("link", link, Expand(wantLink));
                    }

                    break;
                }

            case "ranking_forget":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.ForgetRanking(k)));
                    break;
                }

            case "alias_add":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    var a = Str(step["alias"], rep);
                    CheckStatus(step, Call(() => c.AddAlias(a, k)));
                    break;
                }

            case "alias_remove":
                {
                    var c = CoreOf(l);
                    var a = Str(step["alias"], rep);
                    CheckStatus(step, Call(() => c.RemoveAlias(a)));
                    break;
                }

            case "alias_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<(string Alias, string ItemKey)> list = [];
                    CheckStatus(step, Call(() => list = c.Aliases()));
                    if (e.GetValueOrDefault("count") is long n)
                    {
                        Eq("alias count", (long)list.Count, n);
                    }

                    if (e.GetValueOrDefault("alias_pairs") is List<object?> pairs)
                    {
                        EqList("alias pairs", list.Select(p => $"{p.Alias}={p.ItemKey}"), pairs.Select(p => $"{Expand((string)((List<object?>)p!)[0]!)}={Expand((string)((List<object?>)p!)[1]!)}"));
                    }

                    break;
                }

            case "hotkey_set":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    var combo = Str(step["combo"], rep);
                    CheckStatus(step, Call(() => c.SetHotkey(combo, k)));
                    break;
                }

            case "hotkey_remove":
                {
                    var c = CoreOf(l);
                    var k = Str(step["item_key"], rep);
                    CheckStatus(step, Call(() => c.RemoveHotkey(k)));
                    break;
                }

            case "hotkey_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<(string Combo, string ItemKey)> list = [];
                    CheckStatus(step, Call(() => list = c.Hotkeys()));
                    if (e.GetValueOrDefault("hotkey_pairs") is List<object?> pairs)
                    {
                        EqList("hotkey pairs", list.Select(p => $"{p.Combo}={p.ItemKey}"), pairs.Select(p => $"{Expand((string)((List<object?>)p!)[0]!)}={Expand((string)((List<object?>)p!)[1]!)}"));
                    }

                    break;
                }

            case "snippet_add":
                {
                    var name = Str(step["name"], rep);
                    var kw = Str(step["keyword"], rep);
                    if (IsHex(step["text"]))
                    {
                        CheckStatus(step, WithHandle(l, h => RawSnippetAdd(h, Encoding.UTF8.GetBytes(name), Encoding.UTF8.GetBytes(kw), Bytes(step["text"]))));
                        break;
                    }

                    var text2 = Str(step["text"], rep);
                    var c = CoreOf(l);
                    long id = 0;
                    CheckStatus(step, Call(() => id = c.AddSnippet(name, kw, text2)));
                    if (e.GetValueOrDefault("id_min") is long min && id < min)
                    {
                        throw Fail($"id {id} below {min}");
                    }

                    Bind(step, new IntBound(id));
                    break;
                }

            case "snippet_update":
                {
                    var c = CoreOf(l);
                    var id = Id(step["id"]);
                    var name = Str(step["name"], rep);
                    var kw = Str(step["keyword"], rep);
                    var t = Str(step["text"], rep);
                    CheckStatus(step, Call(() => c.UpdateSnippet(id, name, kw, t)));
                    break;
                }

            case "snippet_remove":
                {
                    var c = CoreOf(l);
                    var id = Id(step["id"]);
                    CheckStatus(step, Call(() => c.RemoveSnippet(id)));
                    break;
                }

            case "snippet_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<Snippet> list = [];
                    CheckStatus(step, Call(() => list = c.GetSnippets()));
                    if (e.GetValueOrDefault("count") is long n)
                    {
                        Eq("snippet count", (long)list.Count, n);
                    }

                    if (e.GetValueOrDefault("keywords") is List<object?> kws)
                    {
                        EqList("snippet keywords", list.Select(s => s.Keyword), kws.Cast<string>());
                    }

                    if (e.GetValueOrDefault("snippets") is List<object?> ss)
                    {
                        EqList("snippets", list.Select(s => $"{s.Keyword} {s.IsDisabled}"), ss.Cast<Dictionary<string, object?>>().Select(s => $"{s["keyword"]} {(s.GetValueOrDefault("flags") as List<object?> ?? []).Contains("disabled")}"));
                    }

                    break;
                }

            case "clip_get":
                ClipGet(step, l);
                break;
            case "clip_delete":
                {
                    var c = CoreOf(l);
                    var id = Expand((string)step["id"]!);
                    CheckStatus(step, Call(() => c.DeleteClip(id)));
                    break;
                }

            case "clip_set_pinned":
                {
                    var c = CoreOf(l);
                    var id = Expand((string)step["id"]!);
                    var pinned = step.GetValueOrDefault("pinned") as bool? ?? false;
                    CheckStatus(step, Call(() => c.SetClipPinned(id, pinned)));
                    break;
                }

            case "text_input_set":
                RunTextInputSet(step, l);
                break;

            case "text_input_clear":
                CheckStatus(step, Call(() => CoreOf(l).ClearTextInput()));
                break;

            case "locale_set":
                {
                    var tz = step.GetValueOrDefault("time_zone") as string;
                    var cycle = (HourCycle)(uint)(step.GetValueOrDefault("hour_cycle") as long? ?? 0);
                    CheckStatus(step, Call(() => CoreOf(l).SetLocale(tz, cycle)));
                    break;
                }

            case "clip_clear":
                {
                    var c = CoreOf(l);
                    ulong removed = 0;
                    var mode = step["mode"] as string;
                    var before = DateTimeOffset.FromUnixTimeMilliseconds(_now0 + (step.GetValueOrDefault("before_plus_ms") as long? ?? 0));
                    CheckStatus(step, Call(() => removed = mode switch
                    {
                        "all" => c.ClearClips(ClipClear.All),
                        "last_used_before" => c.ClearClips(ClipClear.LastUsedBefore, before),
                        "unpinned" => c.ClearClips(ClipClear.Unpinned),
                        "unpinned_before" => c.ClearClips(ClipClear.UnpinnedLastUsedBefore, before),
                        _ => throw Fail($"unknown clear mode {mode}"),
                    }));
                    if (e.GetValueOrDefault("removed") is long w)
                    {
                        Eq("removed", (long)removed, w);
                    }

                    break;
                }

            case "ranking_clear":
                {
                    var c = CoreOf(l);
                    CheckStatus(step, Call(c.ClearLearnedHistory));
                    break;
                }

            case "shortcuts_dangling":
                {
                    var c = CoreOf(l);
                    var d = default(DanglingShortcuts);
                    CheckStatus(step, Call(() => d = c.GetDanglingShortcuts()));
                    if (e.GetValueOrDefault("aliases") is long a)
                    {
                        Eq("aliases", (long)d.Aliases, a);
                    }

                    if (e.GetValueOrDefault("hotkeys") is long h)
                    {
                        Eq("hotkeys", (long)d.Hotkeys, h);
                    }

                    break;
                }

            case "index_status":
                IndexStatusStep(step, l);
                break;
            case "clip_mirror_cap":
                {
                    var c = CoreOf(l);
                    var n = (uint)(long)step["items"]!;
                    CheckStatus(step, Call(() => TestHooks.SetClipMirrorCap(c, n)));
                    break;
                }

            case "wait_event":
                Bind(step, new PosBound(WaitEvent(l, (string)step["kind"]!, step.GetValueOrDefault("match") as Dictionary<string, object?>, (step.GetValueOrDefault("timeout_ms") as long? ?? 10_000) / 1000.0)));
                break;
            case "expect_order":
                var last = -1;
                foreach (var name in ((List<object?>)step["events"]!).Cast<string>())
                {
                    var p = _bound.GetValueOrDefault(name) is PosBound pb ? pb.Pos : throw Fail($"{name} is not a bound event");
                    if (p <= last)
                    {
                        throw Fail($"event {name} came before the one bound earlier");
                    }

                    last = p;
                }

                break;
            case "mark":
                lock (_rec[l].Gate)
                {
                    _marks[l] = _rec[l].Events.Count;
                }

                break;
            case "expect_no_event":
            case "expect_events":
                Barrier(l);
                var count = Unclaimed(l, (string)step["kind"]!, step.GetValueOrDefault("match") as Dictionary<string, object?>);
                Eq($"unclaimed {step["kind"]} events since the mark", (long)count, op == "expect_no_event" ? 0 : (long)step["count"]!);
                break;
            case "parallel":
                Parallel(step, l);
                break;
            case "on_next_event":
                OnNextEvent(step, l);
                break;
            case "wait_hook":
                var statuses = _rec[l].Wait<List<string>>(10, "the hook", () =>
                {
                    var s = _rec[l].HookStatuses;
                    _rec[l].HookStatuses = null;
                    return s;
                });
                if (e.GetValueOrDefault("statuses") is List<object?> ws)
                {
                    EqList("hook statuses", statuses, ws.Cast<string>());
                }

                break;
            case "plugin_install" or "plugin_install_box" or "scripts_install" or "plugin_list" or "plugin_set_enabled" or "plugin_remove":
                PluginOp(step, l, rep);
                break;
            case "processes_set" or "open_windows_set" or "contacts_set" or "reminders_set" or "app_notes_set" or "menu_items_set" or "lookup_answer" or "lookup_clear" or "audio_devices_set" or "timer_list" or "timer_edit" or "snippet_render":
                SysOp(step, e, l);
                break;
            case "calc_history_delete":
                {
                    var key = Str(step.GetValueOrDefault("item_key"), rep);
                    CheckStatus(step, Call(() => CoreOf(l).DeleteCalcHistoryEntry(key)));
                    break;
                }
            case "calc_history_clear":
                {
                    ulong removed = 0;
                    CheckStatus(step, Call(() => removed = CoreOf(l).ClearCalcHistory()));
                    if (e.GetValueOrDefault("removed") is long want)
                    {
                        Eq("removed", (long)removed, want);
                    }
                    break;
                }
            case "window_place" or "window_command_list" or "window_command_add" or "window_command_update" or "window_command_remove"
                or "window_layout_save" or "window_layout_list" or "window_layout_remove":
                WindowOp(step, l, rep);
                break;
            case "misuse":
                Misuse.Run((string)step["case"]!, this, l);
                break;
            default:
                throw Fail($"unknown op {op}");
        }
    }
}
