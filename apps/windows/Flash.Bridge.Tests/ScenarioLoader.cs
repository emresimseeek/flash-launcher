using System.Text.Json;

namespace Flash.Bridge.Tests;

internal static class Loader
{
    internal static readonly string Directory = FindDirectory();

    internal static readonly string[] Areas =
    [
        "apps", "home", "actions", "ranking", "calculator", "commands", "shortcuts", "clipboard", "snippets", "files", "settings",
        "persistence", "concurrency", "shutdown", "cancellation", "misuse", "faults", "fallbacks", "plugins", "scripts",
        "processes", "audio", "timers", "text", "windows", "root", "devtools", "open_windows", "keys", "menu_items",
        "links", "lookups", "projects", "account", "contacts", "reminders", "app_notes", "emoji", "small_wins", "notes", "pack16_a",
    ];

    private static string FindDirectory()
    {
        // Copied next to the test binary by the csproj.
        var copied = Path.Combine(AppContext.BaseDirectory, "scenarios");
        return System.IO.Directory.Exists(copied) ? copied : throw new ScenarioFailure("no scenarios next to the test binary");
    }

    internal static LoadedFile LoadArea(string area) =>
        Load(File.ReadAllBytes(Path.Combine(Directory, $"{area}.json")), $"{area}.json");

    /// <summary>JsonDocument keeps both duplicates; the conversion refuses a name it has seen.</summary>
    private static object? Convert(JsonElement e, string path)
    {
        switch (e.ValueKind)
        {
            case JsonValueKind.Object:
                var o = new Dictionary<string, object?>();
                foreach (var p in e.EnumerateObject())
                {
                    if (!o.TryAdd(p.Name, Convert(p.Value, $"{path}.{p.Name}")))
                    {
                        throw new ScenarioFailure($"{path}: duplicate key {p.Name}");
                    }
                }

                return o;
            case JsonValueKind.Array:
                return e.EnumerateArray().Select((v, i) => Convert(v, $"{path}[{i}]")).ToList();
            case JsonValueKind.String:
                return e.GetString();
            case JsonValueKind.Number:
                return e.TryGetInt64(out var n) ? n : throw new ScenarioFailure($"{path}: not an integer");
            case JsonValueKind.True:
                return true;
            case JsonValueKind.False:
                return false;
            case JsonValueKind.Null:
                return null;
            default:
                throw new ScenarioFailure($"{path}: unknown value");
        }
    }

    private static void Check(object? v, Field f, string path)
    {
        if (f.Object is { } schema)
        {
            if (f.Many)
            {
                var list = v as List<object?> ?? throw new ScenarioFailure($"{path}: not an array");
                for (var i = 0; i < list.Count; i++)
                {
                    CheckObject(list[i], schema, $"{path}[{i}]");
                }
            }
            else
            {
                CheckObject(v, schema, path);
            }

            return;
        }

        switch (f.Type)
        {
            case FieldType.Str when v is string:
            case FieldType.Int when v is long:
            case FieldType.Bool when v is bool:
            case FieldType.IdRef when v is long or string:
                return;
            case FieldType.Text:
                CheckText(v, path);
                return;
            case FieldType.Strs when v is List<object?> l && l.All(x => x is string):
                return;
            case FieldType.Texts when v is List<object?> l:
                for (var i = 0; i < l.Count; i++)
                {
                    CheckText(l[i], $"{path}[{i}]");
                }

                return;
            case FieldType.Decision when v is string:
                return;
            case FieldType.Decision:
                var kind = v is Dictionary<string, object?> dict && dict.TryGetValue("kind", out var k) ? k as string : null;
                string[] req = kind == "expand_template"
                    ? ["kind", "erase", "text"]
                    : ["kind", "erase", "cursor_back", "mode", "text"];
                CheckObject(
                    v,
                    new() { ["kind"] = FieldType.Str, ["erase"] = FieldType.Int, ["cursor_back"] = FieldType.Int, ["mode"] = FieldType.Str, ["text"] = FieldType.Str },
                    path,
                    req);
                return;
            case FieldType.Ranges when v is List<object?> l && l.All(x => x is List<object?> p && p.Count == 2 && p.All(y => y is long)):
            case FieldType.Pairs when v is List<object?> l2 && l2.All(x => x is List<object?> p && p.Count == 2 && p.All(y => y is string)):
                return;
            case FieldType.ActionRows when v is List<object?> rows && rows.All(x => x is List<object?> r && r.Count == 5 && r.All(y => y is long)):
                return;
            case FieldType.ActionRows when v is Dictionary<string, object?> perOs:
                CheckObject(perOs, new() { ["macos"] = FieldType.ActionRows, ["windows"] = FieldType.ActionRows }, path, ["macos", "windows"]);
                return;
            case FieldType.Sections when v is List<object?> parts && parts.Count is 3 or 4 && parts.All(y => y is long):
                return;
            case FieldType.Sections:
                CheckObject(
                    v,
                    new() { ["flash_rows"] = FieldType.Int, ["pinned"] = FieldType.Int, ["suggested"] = FieldType.Int, ["commands"] = FieldType.Int },
                    path,
                    ["flash_rows", "pinned", "suggested"]);
                return;
            case FieldType.KeyFlags when v is List<object?> pairs && pairs.All(x => x is List<object?> p && p.Count == 2 && p[0] is string && p[1] is bool):
                return;
            case FieldType.PluginRows when v is List<object?> rows && rows.All(x => x is List<object?> r && r.Count == 3 && r[0] is string && r[1] is string && r[2] is List<object?> f && f.All(y => y is string)):
                return;
            case FieldType.AnyArray when v is List<object?>:
                return;
            case FieldType.StatusMap when v is Dictionary<string, object?> m && m.Values.All(x => x is List<object?> l && l.All(y => y is string)):
                return;
            case FieldType.Steps when v is List<object?> steps:
                for (var i = 0; i < steps.Count; i++)
                {
                    CheckStep(steps[i], $"{path}[{i}]");
                }

                return;
            case FieldType.Threads when v is List<object?> threads:
                for (var t = 0; t < threads.Count; t++)
                {
                    var steps = threads[t] as List<object?> ?? throw new ScenarioFailure($"{path}[{t}]: not an array");
                    for (var i = 0; i < steps.Count; i++)
                    {
                        CheckStep(steps[i], $"{path}[{t}][{i}]");
                        if (!Schema.ParallelOps.Contains((string)((Dictionary<string, object?>)steps[i]!)["op"]!))
                        {
                            throw new ScenarioFailure($"{path}[{t}][{i}]: not allowed in parallel");
                        }
                    }
                }

                return;
            default:
                throw new ScenarioFailure($"{path}: not a {f.Type}");
        }
    }

    private static void CheckText(object? v, string path)
    {
        if (v is string)
        {
            return;
        }

        var o = v as Dictionary<string, object?> ?? throw new ScenarioFailure($"{path}: not a text");
        var keys = string.Join(",", o.Keys.Order(StringComparer.Ordinal));
        if (!((keys == "hex" && o["hex"] is string) || (keys == "repeat,times" && o["repeat"] is string && o["times"] is long)))
        {
            throw new ScenarioFailure($"{path}: unknown text form");
        }
    }

    private static void CheckObject(object? v, Dictionary<string, Field> schema, string path, string[]? required = null)
    {
        var o = v as Dictionary<string, object?> ?? throw new ScenarioFailure($"{path}: not an object");
        foreach (var (k, value) in o)
        {
            if (!schema.TryGetValue(k, out var f))
            {
                throw new ScenarioFailure($"{path}: unknown field {k}");
            }

            Check(value, f, $"{path}.{k}");
        }

        foreach (var r in required ?? [])
        {
            if (!o.ContainsKey(r))
            {
                throw new ScenarioFailure($"{path}: missing {r}");
            }
        }
    }

    private static void CheckStep(object? v, string path)
    {
        CheckObject(v, Schema.Step, path, ["op"]);
        var s = (Dictionary<string, object?>)v!;
        var op = s["op"] as string ?? throw new ScenarioFailure($"{path}: op is not a string");
        if (!Schema.Ops.TryGetValue(op, out var allowed))
        {
            throw new ScenarioFailure($"{path}: unknown op {op}");
        }

        string[] common = ["op", "as", "core", "label", "expect"];
        foreach (var k in s.Keys.Where(k => !common.Contains(k) && !allowed.Fields.Contains(k)))
        {
            throw new ScenarioFailure($"{path}: op {op} takes no field {k}");
        }

        if (s.GetValueOrDefault("expect") is Dictionary<string, object?> e)
        {
            foreach (var k in e.Keys.Where(k => k != "status" && !allowed.Expects.Contains(k)))
            {
                throw new ScenarioFailure($"{path}: op {op} takes no expect.{k}");
            }
        }

        if (s.GetValueOrDefault("calls") is List<object?> calls &&
            calls.Any(c => !Schema.HookOps.Contains((string)((Dictionary<string, object?>)c!)["op"]!)))
        {
            throw new ScenarioFailure($"{path}: a call not allowed in a hook");
        }

        if (op == "parallel" && s.GetValueOrDefault("threads") is List<object?> threads &&
            threads.Count(t => ((List<object?>)t!).Any(x => ((Dictionary<string, object?>)x!)["op"] is "key" or "keys")) > 1)
        {
            throw new ScenarioFailure($"{path}: key and keys may run on one thread only");
        }
    }

    private static void SettleRule(LoadedScenario s)
    {
        var dirty = false;
        for (var i = 0; i < s.Steps.Count; i++)
        {
            var st = s.Steps[i];
            var op = st["op"] as string;
            var p = st.GetValueOrDefault("path") as string ?? "";
            var from = st.GetValueOrDefault("from") as string ?? "";
            var to = st.GetValueOrDefault("to") as string ?? "";
            if (op == "write_config" || (op is "write_file" or "remove_path" && p.EndsWith("config.toml", StringComparison.Ordinal)) ||
                (op == "rename_path" && (from.EndsWith("config.toml", StringComparison.Ordinal) || to.EndsWith("config.toml", StringComparison.Ordinal))))
            {
                dirty = true;
            }
            else if (op is "wait_event" or "config_settle")
            {
                dirty = false;
            }
            else if (op is "expect_no_event" or "expect_events" && dirty &&
                st.GetValueOrDefault("kind") is "settings_changed" or "error" or "shortcuts_dangling_changed")
            {
                throw new ScenarioFailure($"{s.Name}: step {i}: a no-event check after a config.toml disk op needs a config_settle or wait_event first");
            }
        }
    }

    internal static LoadedFile Load(byte[] bytes, string file)
    {
        using var doc = JsonDocument.Parse(bytes);
        var root = Convert(doc.RootElement, file);
        var o = root as Dictionary<string, object?> ?? throw new ScenarioFailure($"{file}: not an object");
        foreach (var k in o.Keys.Where(k => k is not ("format" or "area" or "scenarios")))
        {
            throw new ScenarioFailure($"{file}: unknown field {k}");
        }

        if (o.GetValueOrDefault("format") is not long || o.GetValueOrDefault("area") is not string || o.GetValueOrDefault("scenarios") is not List<object?> all)
        {
            throw new ScenarioFailure($"{file}: format, area and scenarios are required");
        }

        // Each scenario on its own, so an error names the scenario.
        foreach (var s in all)
        {
            var name = (s as Dictionary<string, object?>)?.GetValueOrDefault("name") as string ?? $"{file}: a scenario";
            CheckObject(s, Schema.Scenario, name);
        }
        if ((long)o["format"]! != 1)
        {
            throw new ScenarioFailure($"{file}: format is not 1");
        }

        var list = new List<LoadedScenario>();
        foreach (var s in ((List<object?>)o["scenarios"]!).Cast<Dictionary<string, object?>>())
        {
            foreach (var r in new[] { "name", "doc", "steps" })
            {
                if (!s.ContainsKey(r))
                {
                    throw new ScenarioFailure($"{file}: scenario without {r}");
                }
            }

            var name = (string)s["name"]!;
            var parts = name.Split('.');
            if (parts.Length < 2 || parts.Any(p => p.Length == 0 || !p.All(c => c is (>= 'a' and <= 'z') or (>= '0' and <= '9') or '_')))
            {
                throw new ScenarioFailure($"{file}: scenario name {name} is not dotted lower snake_case");
            }

            var loaded = new LoadedScenario(
                name,
                s.GetValueOrDefault("review") as bool? ?? false,
                s.GetValueOrDefault("tree") as Dictionary<string, object?>,
                s.GetValueOrDefault("config_toml") as string,
                ((List<object?>)s["steps"]!).Cast<Dictionary<string, object?>>().ToList());
            SettleRule(loaded);
            list.Add(loaded);
        }

        return new LoadedFile((string)o["area"]!, list);
    }
}
