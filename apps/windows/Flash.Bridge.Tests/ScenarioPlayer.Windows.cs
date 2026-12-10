using System.Globalization;
using Flash.Core;

namespace Flash.Bridge.Tests;

internal sealed unsafe partial class ScenarioPlayer
{
    private void WindowOp(Dictionary<string, object?> step, int l, long? rep)
    {
        var c = CoreOf(l);
        var expect = ExpectOf(step);
        switch ((string)step["op"]!)
        {
            case "window_place":
                WindowPlaceOp(step, expect, c);
                break;
            case "window_command_list":
                {
                    IReadOnlyList<WindowCommandEntry> list = [];
                    CheckStatus(step, Call(() => list = c.WindowCommands()));
                    if (expect.GetValueOrDefault("count") is long wantCount)
                    {
                        Eq("count", (long)list.Count, wantCount);
                    }
                    if (expect.GetValueOrDefault("keys") is List<object?> wantKeys)
                    {
                        var gotKeys = list.Select(x => x.ItemKey).ToHashSet(StringComparer.Ordinal);
                        foreach (var key in wantKeys.Cast<string>())
                        {
                            if (!gotKeys.Contains(key))
                            {
                                throw Fail($"window_command_list missing {key}");
                            }
                        }
                    }
                    break;
                }
            case "window_command_add":
                {
                    var spec = ParseWindowSpec(step, rep);
                    long id = 0;
                    var status = Call(() => id = c.AddWindowCommand(spec));
                    CheckStatus(step, status);
                    if (status == "ok")
                    {
                        Bind(step, new IntBound(id));
                    }
                    break;
                }
            case "window_command_update":
                {
                    var id = Id(step["id"]);
                    var spec = ParseWindowSpec(step, rep);
                    CheckStatus(step, Call(() => c.UpdateWindowCommand(id, spec)));
                    break;
                }
            case "window_command_remove":
                {
                    var id = Id(step["id"]);
                    CheckStatus(step, Call(() => c.RemoveWindowCommand(id)));
                    break;
                }
            case "window_layout_save":
                WindowLayoutSaveOp(step, expect, c, rep);
                break;
            case "window_layout_list":
                {
                    IReadOnlyList<WindowLayout> list = [];
                    CheckStatus(step, Call(() => list = c.WindowLayouts()));
                    if (expect.GetValueOrDefault("names") is List<object?> wantNames)
                    {
                        EqList("names", list.Select(x => x.Name), wantNames.Cast<string>());
                    }
                    if (expect.GetValueOrDefault("count") is long wantCount)
                    {
                        Eq("count", (long)list.Count, wantCount);
                    }
                    break;
                }
            case "window_layout_remove":
                {
                    var id = Id(step["id"]);
                    CheckStatus(step, Call(() => c.RemoveWindowLayout(id)));
                    break;
                }
            default:
                throw Fail($"unknown window op {step["op"]}");
        }
    }

    private void WindowPlaceOp(Dictionary<string, object?> step, Dictionary<string, object?> expect, Flash.Core.Core c)
    {
        var screens = ParseWindowScreens(step.GetValueOrDefault("screens"));
        var win = ParseWindowRect(step.GetValueOrDefault("window"));
        var token = (ulong)((step.GetValueOrDefault("token") as long?) ?? 0L);
        var layoutId = step.ContainsKey("layout_id") ? Id(step["layout_id"]) : 0L;
        var entry = (uint)((step.GetValueOrDefault("entry") as long?) ?? 0L);
        var rawCmd = step.GetValueOrDefault("command") as string ?? string.Empty;
        var cmd = rawCmd.StartsWith('$') ? Id(rawCmd).ToString(CultureInfo.InvariantCulture) : rawCmd;
        WindowPlacement result = default;
        var status = Call(() => result = c.WindowPlace(new WindowRequest(screens, win, token, cmd, layoutId, entry)));
        CheckStatus(step, status);
        if (status != "ok")
        {
            return;
        }
        if (expect.GetValueOrDefault("screen") is long wantScreen)
        {
            Eq("screen", (long)result.Screen, wantScreen);
        }
        if (expect.GetValueOrDefault("frame") is List<object?> wantFrame)
        {
            var want = ParseDoubles(wantFrame, 4);
            var got = new[] { result.Frame.X, result.Frame.Y, result.Frame.Width, result.Frame.Height };
            for (int i = 0; i < 4; i++)
            {
                if (Math.Abs(got[i] - want[i]) > 1e-6)
                {
                    throw Fail($"frame[{i}]: got {got[i]}, want {want[i]}");
                }
            }
        }
        if (expect.GetValueOrDefault("flags") is List<object?> wantFlags)
        {
            var gotFlags = new List<string>();
            if (result.Flags.HasFlag(WindowPlacementFlags.Unchanged))
            {
                gotFlags.Add("unchanged");
            }
            if (result.Flags.HasFlag(WindowPlacementFlags.NothingToRestore))
            {
                gotFlags.Add("nothing_to_restore");
            }
            if (result.Flags.HasFlag(WindowPlacementFlags.NoOtherScreen))
            {
                gotFlags.Add("no_other_screen");
            }
            EqList("flags", gotFlags, wantFlags.Cast<string>());
        }
    }

    private void WindowLayoutSaveOp(
        Dictionary<string, object?> step,
        Dictionary<string, object?> expect,
        Flash.Core.Core c,
        long? rep)
    {
        var name = Str(step["name"], rep);
        var layoutId = step.ContainsKey("layout_id") ? Id(step["layout_id"]) : 0L;
        var others = (step.GetValueOrDefault("others") as string) == "minimize"
            ? WindowLayoutOthers.Minimize
            : WindowLayoutOthers.Leave;
        var screens = ParseWindowScreens(step.GetValueOrDefault("screens"));
        var windows = new List<WindowLayoutDraftWindow>();
        if (step.GetValueOrDefault("draft_windows") is List<object?> rawWins)
        {
            foreach (var item in rawWins)
            {
                if (item is not List<object?> row || row.Count != 5 || row[0] is not string app)
                {
                    throw Fail("draft_windows entry must be [app, x, y, w, h]");
                }
                var nums = ParseDoubles(row.Skip(1).ToList(), 4);
                windows.Add(new WindowLayoutDraftWindow(app, new WindowRect(nums[0], nums[1], nums[2], nums[3])));
            }
        }
        SavedWindowLayout saved = default;
        var status = Call(() => saved = c.SaveWindowLayout(new WindowLayoutDraft(name, screens, windows, layoutId, others)));
        CheckStatus(step, status);
        if (status != "ok")
        {
            return;
        }
        Bind(step, new IntBound(saved.Id));
        if (expect.GetValueOrDefault("count") is long wantDropped)
        {
            Eq("dropped", (long)saved.Dropped, wantDropped);
        }
    }

    private WindowCommandSpec ParseWindowSpec(Dictionary<string, object?> step, long? rep)
    {
        var name = Str(step["name"], rep);
        var anchor = ParseWindowAnchor(step.GetValueOrDefault("anchor") as string ?? "top_left");
        var width = ParseWindowLength(step.GetValueOrDefault("width"));
        var height = ParseWindowLength(step.GetValueOrDefault("height"));
        var offsetX = step.ContainsKey("offset_x") ? ParseWindowLength(step["offset_x"]) : new WindowLength(0, WindowUnit.Percent);
        var offsetY = step.ContainsKey("offset_y") ? ParseWindowLength(step["offset_y"]) : new WindowLength(0, WindowUnit.Percent);
        return new WindowCommandSpec(name, anchor, width, height, offsetX, offsetY);
    }

    private WindowAnchor ParseWindowAnchor(string name) => name switch
    {
        "top_left" => WindowAnchor.TopLeft,
        "top" => WindowAnchor.Top,
        "top_right" => WindowAnchor.TopRight,
        "left" => WindowAnchor.Left,
        "center" => WindowAnchor.Center,
        "right" => WindowAnchor.Right,
        "bottom_left" => WindowAnchor.BottomLeft,
        "bottom" => WindowAnchor.Bottom,
        "bottom_right" => WindowAnchor.BottomRight,
        _ => throw Fail($"unknown anchor {name}"),
    };

    private WindowLength ParseWindowLength(object? raw)
    {
        if (raw is not List<object?> list || list.Count != 2 || list[1] is not string unitName)
        {
            throw Fail("window length must be [value, unit]");
        }
        var value = ParseDouble(list[0]);
        var unit = unitName == "points" ? WindowUnit.Points : WindowUnit.Percent;
        return new WindowLength(value, unit);
    }

    private List<WindowScreen> ParseWindowScreens(object? raw)
    {
        var outList = new List<WindowScreen>();
        if (raw is not List<object?> rows)
        {
            return outList;
        }
        foreach (var item in rows)
        {
            if (item is not List<object?> row)
            {
                throw Fail("screen row must be an array");
            }
            var n = ParseDoubles(row, 9);
            outList.Add(new WindowScreen(
                new WindowRect(n[0], n[1], n[2], n[3]),
                new WindowRect(n[4], n[5], n[6], n[7]),
                n[8]));
        }
        return outList;
    }

    private WindowRect ParseWindowRect(object? raw)
    {
        if (raw is not List<object?> list)
        {
            throw Fail("window rect missing");
        }
        var n = ParseDoubles(list, 4);
        return new WindowRect(n[0], n[1], n[2], n[3]);
    }

    private double[] ParseDoubles(List<object?> list, int count)
    {
        if (list.Count != count)
        {
            throw Fail($"expected {count} numbers");
        }
        var outArr = new double[count];
        for (int i = 0; i < count; i++)
        {
            outArr[i] = ParseDouble(list[i]);
        }
        return outArr;
    }

    private double ParseDouble(object? value) => value switch
    {
        double d => d,
        long l => l,
        int i => i,
        _ => throw Fail($"expected number, got {value}"),
    };
}
