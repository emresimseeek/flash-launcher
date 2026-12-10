using System.Text;
using Flash.Core;
using Flash.Core.Native;
using FlashAction = Flash.Core.FlashAction;
using FlashCore = Flash.Core.Native.FlashCore;

namespace Flash.Bridge.Tests;

/// <summary>The step dispatcher.</summary>
internal sealed unsafe partial class ScenarioPlayer
{
    private static Dictionary<string, object?> ExpectOf(Dictionary<string, object?> step) =>
        step.GetValueOrDefault("expect") as Dictionary<string, object?> ?? [];

    private void Run(Dictionary<string, object?> step, long? rep)
    {
        var l = Label(step);
        var e = ExpectOf(step);
        var op = (string)step["op"]!;
        switch (op)
        {
            case "start":
                if (_cores[l] != null || _raw[l] != 0)
                {
                    throw Fail("start: already running");
                }

                var (flags, flags2) = StartFlags(step);
                var randomKey = ParseRandomKey(step.GetValueOrDefault("random_key") as string);
                var startStatus = Start(
                    l,
                    step.GetValueOrDefault("decimal_separator") as string,
                    flags,
                    flags2,
                    randomKey,
                    hostServices: step.GetValueOrDefault("host_services") as bool? == true);
                CheckStatus(step, startStatus);
                if (startStatus == "ok" && step.GetValueOrDefault("integration_home") is string rawHome)
                {
                    var expanded = Expand(rawHome);
                    Directory.CreateDirectory(expanded);
                    TestHooks.SetIntegrationHome(CoreOf(l), expanded);
                }
                break;
            case "color_picked":
                OpColorPicked(step, e, l);
                break;
            case "host_secret_put":
                {
                    var key = Encoding.UTF8.GetString(Bytes(step.GetValueOrDefault("key"), rep));
                    var val = Bytes(step.GetValueOrDefault("value"), rep);
                    _hostServices[l].Put(key, val);
                    break;
                }
            case "account_get":
                OpAccountGet(step, e, l);
                break;
            case "account_sign_in":
                CheckStatus(step, Call(() => CoreOf(l).SignIn()));
                break;
            case "account_sign_out":
                OpAccountSignOut(step, e, l);
                break;
            case "restart":
                Eq("restart flush", Flush(l, 5000), "ok");
                Free(l);
                Eq("restart start", Start(l, _separator[l], _flags[l], _flags2[l], _randomKey[l], _hostServicesOn[l]), "ok");
                foreach (var k in _bound.Where(kv => kv.Value is QueryBound).Select(kv => kv.Key).ToList())
                {
                    _bound.Remove(k);
                }

                break;
            case "free":
                Free(l);
                break;
            case "flush":
                CheckStatus(step, Flush(l, step.GetValueOrDefault("timeout_ms") as long? ?? 5000));
                break;
            case "set_clock":
                long targetMs;
                if (step.GetValueOrDefault("at_ms") is long atMs)
                {
                    targetMs = atMs;
                }
                else
                {
                    var offset = (step.GetValueOrDefault("plus_ms") as long? ?? 0) + ((step.GetValueOrDefault("plus_days") as long? ?? 0) * 86_400_000);
                    if (offset < _clock)
                    {
                        throw Fail("set_clock offsets must never decrease");
                    }

                    _clock = offset;
                    targetMs = _now0 + offset;
                }

                if (_rawMode)
                {
                    CheckStatus(step, Raw.Name(Raw.Done(NativeMethods.flash_test_set_clock((FlashCore*)_raw[l], targetMs, Raw.E))));
                }
                else
                {
                    var c = CoreOf(l);
                    CheckStatus(step, Call(() => TestHooks.SetClock(c, targetMs)));
                }

                break;
            case "abi":
                if (e.GetValueOrDefault("abi_version") is long abi)
                {
                    Eq("abi_version", (long)Flash.Core.FlashCore.AbiVersion(), abi);
                }

                if (e.GetValueOrDefault("build_version") is string build)
                {
                    Eq("build_version", Flash.Core.FlashCore.BuildVersion(), build);
                }

                break;
            case "write_file":
                WriteFile(PathOf((string)step["path"]!), step.GetValueOrDefault("hex") is string hx ? System.Convert.FromHexString(hx) : Bytes(step.GetValueOrDefault("text")));
                break;
            case "mkdir":
                System.IO.Directory.CreateDirectory(PathOf((string)step["path"]!));
                break;
            case "remove_path":
                var rp = PathOf((string)step["path"]!);
                if (System.IO.Directory.Exists(rp))
                {
                    System.IO.Directory.Delete(rp, recursive: true);
                }
                else
                {
                    File.Delete(rp);
                }

                break;
            case "rename_path":
                var from = PathOf((string)step["from"]!);
                var to = PathOf((string)step["to"]!);
                System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(to)!);
                if (System.IO.Directory.Exists(from))
                {
                    System.IO.Directory.Move(from, to);
                }
                else
                {
                    File.Move(from, to, overwrite: true);
                }

                break;
            case "write_config":
                WriteConfig(Str(step["toml"], rep, toml: true));
                break;
            case "config_settle":
                WriteConfig(Str(step["toml"], rep, toml: true));
                WaitEvent(l, "settings_changed", new() { ["section"] = step["section"] }, 10);
                break;
            case "config_file":
                var text = File.ReadAllText(System.IO.Path.Combine(Data[l], "config.toml"));
                var lines = text.Split('\n').Select(x => x.Trim()).ToList();
                foreach (var w in (e.GetValueOrDefault("lines") as List<object?> ?? []).Cast<string>())
                {
                    if (!lines.Contains(w))
                    {
                        throw Fail($"config.toml has no line {w}");
                    }
                }

                foreach (var w in (e.GetValueOrDefault("no_lines") as List<object?> ?? []).Cast<string>())
                {
                    if (lines.Contains(w))
                    {
                        throw Fail($"config.toml still has {w}");
                    }
                }

                foreach (var lc in (e.GetValueOrDefault("line_count") as List<object?> ?? []).Cast<Dictionary<string, object?>>())
                {
                    Eq($"lines starting {lc["prefix"]}", (long)lines.Count(x => x.StartsWith((string)lc["prefix"]!, StringComparison.Ordinal)), (long)lc["count"]!);
                }

                if (e.GetValueOrDefault("same_as") is string same)
                {
                    Eq("config.toml bytes", text, _bound.GetValueOrDefault(same) is TextBound tb ? tb.Text : throw Fail($"{same} is not a bound text"));
                }

                Bind(step, new TextBound(text));
                break;
            case "apps_sync":
                var apps = AppList(step, rep);
                if (_rawMode)
                {
                    CheckStatus(step, RawAppsSync(l, apps));
                }
                else
                {
                    var c = CoreOf(l);
                    CheckStatus(step, Call(() => c.AppsSync(apps)));
                }

                break;
            case "apps_changed":
                {
                    var added = Apps(step.GetValueOrDefault("added") as List<object?> ?? [], rep);
                    var removed = (step.GetValueOrDefault("removed") as List<object?> ?? []).Select(x => Str(x, rep)).ToList();
                    var c = CoreOf(l);
                    CheckStatus(step, Call(() => c.AppsChanged(added, removed)));
                    break;
                }

            case "copy":
                Copy(step, l, rep);
                break;
            case "keys":
                {
                    var c = CoreOf(l);
                    var runes = Str(step["text"], rep).EnumerateRunes().ToList();
                    for (var i = 0; i < runes.Count; i++)
                    {
                        var d = default(KeyDecision);
                        var r = runes[i];
                        CheckStatus(step, Call(() => d = c.KeyTyped(KeyEvent.Character(r))));
                        if (i + 1 == runes.Count)
                        {
                            if (e.TryGetValue("last", out var w))
                            {
                                DecisionMatches(w, d);
                            }
                        }
                        else if (e.ContainsKey("others") && d.Expand)
                        {
                            throw Fail($"key {i} expanded");
                        }
                    }

                    break;
                }

            case "key":
                {
                    var c = CoreOf(l);
                    var k = Key(step.GetValueOrDefault("kind") as string, step.GetValueOrDefault("ch") as string);
                    var d = default(KeyDecision);
                    CheckStatus(step, Call(() => d = c.KeyTyped(k)));
                    if (e.TryGetValue("decision", out var w))
                    {
                        DecisionMatches(w, d);
                    }

                    break;
                }

            case "files_changed":
                FilesChanged(step, l, rep);
                break;
            case "index_scan":
                GuardRoots(l);
                if (_rawMode)
                {
                    CheckStatus(step, Raw.Name(Raw.Done(NativeMethods.flash_index_scan((FlashCore*)_raw[l], Raw.E))));
                }
                else
                {
                    var c = CoreOf(l);
                    CheckStatus(step, Call(c.ScanFiles));
                }

                break;
            case "files_set_blocked":
                {
                    var c = CoreOf(l);
                    var paths = (step.GetValueOrDefault("paths") as List<object?> ?? []).Select(p => Str(p, rep)).ToList();
                    CheckStatus(step, Call(() => c.SetBlockedPaths(paths)));
                    break;
                }

            case "index_set_priority":
                {
                    var c = CoreOf(l);
                    var priority = (step.GetValueOrDefault("priority") as string) switch
                    {
                        "normal" => IndexPriority.Normal,
                        "low" => IndexPriority.Low,
                        var other => throw new ScenarioFailure($"unknown priority {other}"),
                    };
                    CheckStatus(step, Call(() => c.SetIndexPriority(priority)));
                    break;
                }

            case "hotkey_fired":
                {
                    var c = CoreOf(l);
                    var combo = Str(step["combo"], rep);
                    var a = default(FlashAction);
                    CheckStatus(step, Call(() => a = c.HotkeyFired(combo)));
                    CheckAction(e, a);
                    break;
                }

            case "search":
                Search(step, l, rep);
                break;
            case "activate":
                Activate(step, l);
                break;
            case "setting_get":
                CheckStatus(step, GetSetting(l, Str(step["key"], rep), out var v));
                if (e.GetValueOrDefault("value") is string wantV)
                {
                    Eq("value", v, Expand(wantV));
                }

                Bind(step, new TextBound(v));
                break;
            case "setting_set":
                if (_rawMode)
                {
                    var kb = Bytes(step["key"], rep);
                    var vb = Bytes(step["value"], rep, toml: true);
                    FlashStatus s;
                    fixed (byte* kp = kb, vp = vb)
                    {
                        var k1 = kp; var v1 = vp;
                        s = Raw.Done(NativeMethods.flash_setting_set((FlashCore*)_raw[l], k1, (nuint)kb.Length, v1, (nuint)vb.Length, Raw.E));
                    }

                    CheckStatus(step, Raw.Name(s));
                }
                else
                {
                    var c = CoreOf(l);
                    var ks = Str(step["key"], rep);
                    var vs = Str(step["value"], rep, toml: true);
                    CheckStatus(step, Call(() => c.SetSetting(ks, vs)));
                }

                break;
            case "setting_describe":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<SettingDescriptor> list = [];
                    var listed = Call(() => list = c.SettingDescriptors());
                    var i = (int)(step.GetValueOrDefault("index") as long? ?? 0);
                    if (listed != "ok" || i >= list.Count)
                    {
                        CheckStatus(step, listed != "ok" ? listed : "not_found");
                        break;
                    }

                    CheckStatus(step, "ok");
                    var d = list[i];
                    if (e.GetValueOrDefault("key") is string key)
                    {
                        Eq("key", d.Key, key);
                    }

                    if (e.GetValueOrDefault("kind") is string kind)
                    {
                        Eq("kind", new[] { "bool", "integer", "float", "string", "string_list", "string_map", "string_list_map" }[(int)d.Kind], kind);
                    }

                    if (e.GetValueOrDefault("default") is string def)
                    {
                        Eq("default", d.DefaultValue, def);
                    }

                    break;
                }

            case "quicklink_add":
                {
                    var c = CoreOf(l);
                    var name = Str(step["name"], rep);
                    var url = Str(step["url_template"], rep);
                    long id = 0;
                    CheckStatus(step, Call(() => id = c.AddQuicklink(name, url)));
                    if (e.GetValueOrDefault("id_min") is long min && id < min)
                    {
                        throw Fail($"id {id} below {min}");
                    }

                    Bind(step, new IntBound(id));
                    break;
                }

            case "quicklink_update":
                {
                    var c = CoreOf(l);
                    var id = Id(step["id"]);
                    var name = Str(step["name"], rep);
                    var url = Str(step["url_template"], rep);
                    CheckStatus(step, Call(() => c.UpdateQuicklink(id, name, url)));
                    break;
                }

            case "quicklink_remove":
                {
                    var c = CoreOf(l);
                    var id = Id(step["id"]);
                    CheckStatus(step, Call(() => c.RemoveQuicklink(id)));
                    break;
                }

            case "quicklink_list":
                {
                    var c = CoreOf(l);
                    IReadOnlyList<Quicklink> list = [];
                    CheckStatus(step, Call(() => list = c.Quicklinks()));
                    if (e.GetValueOrDefault("names") is List<object?> names)
                    {
                        EqList("quicklink names", list.Select(q => q.Name), names.Cast<string>());
                    }

                    break;
                }

            case "home":
                {
                    var c = CoreOf(l);
                    var limit = (uint)(step.GetValueOrDefault("suggestion_limit") as long? ?? 0);
                    var whatsNew = step.GetValueOrDefault("whats_new") as bool? ?? false;
                    var fillRows = (uint)(step.GetValueOrDefault("fill_rows") as long? ?? 0);
                    (ResultBlock Block, HomeSections Sections)? got = null;
                    CheckStatus(step, Call(() => got = c.Home(limit, whatsNew, fillRows)));
                    if (got is not { } home)
                    {
                        break;
                    }

                    RBlock block;
                    using (home.Block)
                    {
                        block = CopyWrapperBlock(home.Block);
                    }

                    if (e.GetValueOrDefault("sections") is Dictionary<string, object?> want)
                    {
                        EqList(
                            "home sections",
                            new long[] { home.Sections.FlashRows, home.Sections.Pinned, home.Sections.Suggested },
                            new[] { (long)want["flash_rows"]!, (long)want["pinned"]!, (long)want["suggested"]! });
                        if (want.GetValueOrDefault("commands") is long commands)
                        {
                            Eq("home commands", (long)home.Sections.Commands, commands);
                        }
                    }
                    else if (e.ContainsKey("sections"))
                    {
                        throw Fail("home sections are flash_rows, pinned, suggested");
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

                    CheckBlock(block, parts);
                    _bound["last"] = new QueryBound(l, block.QueryNo, [block]);
                    Bind(step, new QueryBound(l, block.QueryNo, [block]));
                    break;
                }

            case "row_item_key":
                {
                    var name = (step.GetValueOrDefault("query") as string ?? "last").TrimStart('$');
                    var qb = _bound.GetValueOrDefault(name) as QueryBound ?? throw Fail($"{name} is not a bound query");
                    var which = step.GetValueOrDefault("block") as string ?? "final";
                    var block = (which == "first" ? qb.Blocks.FirstOrDefault() : qb.Blocks.LastOrDefault())
                        ?? throw Fail("row_item_key needs a block that arrived");
                    var row = (int)(step.GetValueOrDefault("row") as long? ?? 0);
                    if (step.GetValueOrDefault("title") is string t)
                    {
                        row = block.Rows.FindIndex(r => Same(r.Title, t));
                        if (row < 0)
                        {
                            throw Fail($"no row titled {t}");
                        }
                    }

                    var c = CoreOf(l);
                    var key = "";
                    CheckStatus(step, Call(() => key = c.RowItemKey(qb.QueryNo, block.BlockNo, (uint)row)));
                    if (e.GetValueOrDefault("key") is string wantKey)
                    {
                        Eq("row item key", key, Expand(wantKey));
                    }

                    Bind(step, new TextBound(key));
                    break;
                }

            case "row_actions":
                {
                    var name = (step.GetValueOrDefault("query") as string ?? "last").TrimStart('$');
                    var qb = _bound.GetValueOrDefault(name) as QueryBound ?? throw Fail($"{name} is not a bound query");
                    var which = step.GetValueOrDefault("block") as string ?? "final";
                    var block = (which == "first" ? qb.Blocks.FirstOrDefault() : qb.Blocks.LastOrDefault())
                        ?? throw Fail("row_actions needs a block that arrived");
                    var row = (int)(step.GetValueOrDefault("row") as long? ?? 0);
                    if (step.GetValueOrDefault("title") is string t)
                    {
                        row = block.Rows.FindIndex(r => Same(r.Title, t));
                        if (row < 0)
                        {
                            throw Fail($"no row titled {t}");
                        }
                    }

                    var c = CoreOf(l);
                    IReadOnlyList<RowAction> list = [];
                    CheckStatus(step, Call(() => list = c.RowActions(qb.QueryNo, block.BlockNo, (uint)row)));
                    if (list.Any(a => a.Title.Length == 0))
                    {
                        throw Fail("a row action has no title");
                    }

                    if (e.GetValueOrDefault("actions") is List<object?> want)
                    {
                        EqList(
                            "row actions",
                            list.Select(ActionNumbers),
                            want.Select(w => string.Join(",", ((List<object?>)w!).Select(x => (long)x!))));
                    }
                    else if (e.GetValueOrDefault("actions") is Dictionary<string, object?> perOs)
                    {
                        var osKey = OperatingSystem.IsWindows() ? "windows" : "macos";
                        var osWant = (List<object?>)perOs[osKey]!;
                        EqList(
                            "row actions",
                            list.Select(ActionNumbers),
                            osWant.Select(w => string.Join(",", ((List<object?>)w!).Select(x => (long)x!))));
                    }

                    break;
                }

            default:
                RunExtended(op, step, l, e, rep);
                break;
        }
    }
}
