using Flash.Core;
using Flash.Kit.MenuItems;

namespace Flash.Kit.Tests;

public sealed class MenuItemsTests
{
    private static MenuDataNode Leaf(string title, bool enabled = true, bool isChecked = false, string shortcut = "") =>
        new(title, shortcut, enabled, isChecked, false, false, []);

    private static MenuDataNode Sub(string title, params IMenuNode[] items) =>
        new(title, "", true, false, false, true, items);

    private static readonly MenuDataNode _separator = new("", "", true, false, true, false, []);

    private static IReadOnlyList<IMenuNode> NotepadLike() =>
    [
        Sub("&File",
            Leaf("&New\tCtrl+N"),
            Leaf("Save &As...\tCtrl+Shift+S"),
            _separator,
            Sub("Recent", Leaf("(none)", enabled: false)),
            Leaf("E&xit")),
        Sub("&Edit",
            Leaf("&Undo\tCtrl+Z", enabled: false),
            Leaf("Word &Wrap", isChecked: true),
            Leaf("Find && Replace", shortcut: "Ctrl+H")),
    ];

    [Fact]
    public void Nested_paths_keep_parents_preorder_and_split_shortcuts()
    {
        var result = MenuItemsWalker.Walk(NotepadLike(), MenuWalkBudget.Default, CancellationToken.None);

        var titles = result.Records.Select(r => r.Title).ToArray();
        Assert.Equal(["File", "New", "Save As...", "Exit", "Edit", "Word Wrap", "Find & Replace"], titles);
        var file = result.Records[0];
        Assert.Equal(MenuItemFlags.Submenu, file.Flags);
        Assert.Null(file.Parent);

        var saveAs = result.Records.Single(r => r.Title == "Save As...");
        Assert.Equal(0u, saveAs.Parent);
        Assert.Equal("Ctrl+Shift+S", saveAs.Shortcut);
        Assert.Equal(["File", "Save As..."], result.Entries[saveAs.Token].Path);

        var edit = result.Records.Single(r => r.Title == "Edit");
        var editIndex = (uint)result.Records.ToList().IndexOf(edit);
        Assert.All(result.Records.Where(r => r.Title is "Word Wrap" or "Find & Replace"), r => Assert.Equal(editIndex, r.Parent));
        Assert.Equal(MenuItemFlags.Checked, result.Records.Single(r => r.Title == "Word Wrap").Flags);
        Assert.Equal("Ctrl+H", result.Records.Single(r => r.Title == "Find & Replace").Shortcut);

        // Tokens are short, unique and in the core's alphabet; only commands get entries.
        Assert.Equal(result.Records.Count, result.Records.Select(r => r.Token).Distinct().Count());
        Assert.All(result.Records, r => Assert.Matches("^[a-z0-9.]{1,32}$", r.Token));
        Assert.Equal(5, result.CommandCount);
        Assert.False(result.TimedOut);
    }

    [Fact]
    public void Disabled_items_separators_and_dead_submenus_are_left_out()
    {
        var result = MenuItemsWalker.Walk(NotepadLike(), MenuWalkBudget.Default, CancellationToken.None);

        Assert.DoesNotContain(result.Records, r => r.Title is "Undo" or "(none)" or "Recent" or "");
        Assert.DoesNotContain(result.Records, r => r.Flags.HasFlag(MenuItemFlags.Disabled));

        var onlyDisabled = MenuItemsWalker.Walk(
            [Sub("Tools", Sub("Deeper", Leaf("Off", enabled: false)), _separator)],
            MenuWalkBudget.Default, CancellationToken.None);
        Assert.Empty(onlyDisabled.Records);
        Assert.Equal(0, onlyDisabled.CommandCount);
    }

    [Fact]
    public void Depth_and_count_limits_stop_the_walk_and_keep_what_was_read()
    {
        IMenuNode chain = Leaf("Bottom");
        for (var i = 0; i < 8; i++)
        {
            chain = Sub("Level" + i, chain);
        }
        var deep = MenuItemsWalker.Walk([chain], MenuWalkBudget.Default, CancellationToken.None);
        Assert.Empty(deep.Records);

        var wide = Sub("Many", Enumerable.Range(0, 50).Select(i => (IMenuNode)Leaf("Item " + i)).ToArray());
        var capped = MenuItemsWalker.Walk([wide], new MenuWalkBudget(6, 10, TimeSpan.FromSeconds(5)), CancellationToken.None);
        Assert.Equal(10, capped.Records.Count);
        Assert.Equal(9, capped.CommandCount);
    }

    [Fact]
    public void A_slow_app_times_out_with_the_items_read_so_far()
    {
        long now = 0;
        var slow = new SlowNode("Slow", () => now += 1000, Leaf("Late"));
        var result = MenuItemsWalker.Walk(
            [Sub("Fast", Leaf("Early")), slow, Sub("After", Leaf("Never"))],
            new MenuWalkBudget(6, 100, TimeSpan.FromMilliseconds(500)),
            CancellationToken.None,
            () => now);

        Assert.True(result.TimedOut);
        Assert.Contains(result.Records, r => r.Title == "Early");
        Assert.DoesNotContain(result.Records, r => r.Title == "Never");
    }

    [Fact]
    public void A_cancelled_read_returns_nothing_and_a_throwing_node_is_skipped()
    {
        using var cts = new CancellationTokenSource();
        cts.Cancel();
        var cancelled = MenuItemsWalker.Walk(NotepadLike(), MenuWalkBudget.Default, cts.Token);
        Assert.Empty(cancelled.Records);
        Assert.True(cancelled.TimedOut);

        var broken = MenuItemsWalker.Walk([new ThrowingNode(), Sub("Ok", Leaf("Fine"))], MenuWalkBudget.Default, CancellationToken.None);
        Assert.Equal(1, broken.Skipped);
        Assert.Contains(broken.Records, r => r.Title == "Fine");
    }

    [Theory]
    [InlineData("&Open\tCtrl+O", "Open", "Ctrl+O")]
    [InlineData("Save && Close", "Save & Close", "")]
    [InlineData("  &&&Tricky&  ", "&Tricky", "")]
    [InlineData(null, "", "")]
    public void Titles_lose_access_keys_and_keep_their_shortcut(string? raw, string title, string shortcut)
    {
        var clean = MenuItemsWalker.Clean(raw);
        Assert.Equal(title, clean.Title);
        Assert.Equal(shortcut, clean.Shortcut);
    }

    [Fact]
    public async Task The_feed_pushes_on_entry_clears_on_leave_and_ignores_a_stale_read()
    {
        var reader = new FakeReader { Roots = NotepadLike() };
        var h = new Harness(reader);

        await h.Feed.Begin(42, "notepad.exe");
        var (icon, records) = h.Pushes.Last();
        Assert.Equal("notepad.exe", icon);
        Assert.Equal(7, records.Count);
        Assert.Equal(5, h.Feed.CommandCount);
        Assert.Null(h.Statuses.Last());
        Assert.Equal(42, reader.Windows.Single());

        // A read that finishes after the scope was left must not refill the core.
        h.HoldUi = true;
        await h.Feed.Begin(42, "notepad.exe");
        h.Feed.End();
        h.HoldUi = false;
        h.RunHeld();
        Assert.Empty(h.Pushes.Last().Records);
        Assert.False(h.Feed.IsActive);
        Assert.Equal(0, h.Feed.CommandCount);
    }

    [Fact]
    public async Task Unsupported_apps_and_no_window_report_instead_of_failing()
    {
        var empty = new Harness(new FakeReader());
        await empty.Feed.Begin(7, "game.exe");
        Assert.Empty(empty.Pushes.Last().Records);
        Assert.Equal(MenuItemsFeed.NoMenusText, empty.Statuses.Last());

        var throwing = new Harness(new FakeReader { Throw = true });
        await throwing.Feed.Begin(7, "uwp.exe");
        Assert.Equal(MenuItemsFeed.NoMenusText, throwing.Statuses.Last());

        var none = new Harness(new FakeReader { Roots = NotepadLike() });
        await none.Feed.Begin(0, "");
        Assert.Equal(MenuItemsFeed.NoWindowText, none.Statuses.Last());
    }

    [Fact]
    public async Task Pressing_focuses_the_target_before_running_the_item()
    {
        var h = new Harness(new FakeReader { Roots = NotepadLike() });
        await h.Feed.Begin(99, "app.exe");
        var token = h.Pushes.Last().Records.Single(r => r.Title == "Save As...").Token;

        // Running an item hides the launcher, which leaves the scope before the press arrives.
        h.Feed.End();
        string? line = "unset";
        await h.Feed.Press(token, l => line = l);

        Assert.Null(line);
        Assert.Equal(["focus 99", "invoke 99 File>Save As..."], h.Invoker.Calls);

        // The grace is one press: the titles are forgotten afterwards.
        await h.Feed.Press(token, l => line = l);
        Assert.Equal(MenuItemsFeed.GoneText, line);
    }

    [Fact]
    public async Task A_press_after_the_grace_or_a_failed_run_reports_why()
    {
        var h = new Harness(new FakeReader { Roots = NotepadLike() });
        await h.Feed.Begin(5, "app.exe");
        var token = h.Pushes.Last().Records.Single(r => r.Title == "Exit").Token;
        h.Feed.End();
        h.Clock += MenuItemsFeed.PressGraceMs + 1;
        string? line = null;
        await h.Feed.Press(token, l => line = l);
        Assert.Equal(MenuItemsFeed.GoneText, line);
        Assert.Empty(h.Invoker.Calls);

        await h.Feed.Begin(5, "app.exe");
        h.Invoker.Fail = true;
        await h.Feed.Press(token, l => line = l);
        Assert.Equal(MenuItemsFeed.FailedText, line);
        await h.Feed.Press("m999", l => line = l);
        Assert.Equal(MenuItemsFeed.GoneText, line);
    }

    private sealed class Harness
    {
        private readonly List<Action> _held = [];

        public Harness(FakeReader reader)
        {
            Feed = new MenuItemsFeed(
                reader,
                Invoker,
                (icon, records) => Pushes.Add((icon, records)),
                work =>
                {
                    if (HoldUi)
                    {
                        _held.Add(work);
                    }
                    else
                    {
                        work();
                    }
                },
                line => Statuses.Add(line),
                offUi: work =>
                {
                    work();
                    return Task.CompletedTask;
                },
                clockMs: () => Clock);
        }

        public MenuItemsFeed Feed { get; }
        public FakeInvoker Invoker { get; } = new();
        public List<(string Icon, IReadOnlyList<MenuItemRecord> Records)> Pushes { get; } = [];
        public List<string?> Statuses { get; } = [];
        public bool HoldUi { get; set; }
        public long Clock { get; set; } = 1000;

        public void RunHeld()
        {
            foreach (var work in _held)
            {
                work();
            }
            _held.Clear();
        }
    }

    private sealed class FakeReader : IMenuReader
    {
        public IReadOnlyList<IMenuNode> Roots { get; init; } = [];
        public bool Throw { get; init; }
        public List<nint> Windows { get; } = [];

        public IReadOnlyList<IMenuNode> ReadRoots(nint window, CancellationToken ct)
        {
            Windows.Add(window);
            return Throw ? throw new InvalidOperationException("no automation") : Roots;
        }
    }

    private sealed class FakeInvoker : IMenuInvoker
    {
        public List<string> Calls { get; } = [];
        public bool Fail { get; set; }

        public bool Focus(nint window)
        {
            Calls.Add($"focus {window}");
            return true;
        }

        public bool Invoke(nint window, MenuEntry entry)
        {
            Calls.Add($"invoke {window} {string.Join('>', entry.Path)}");
            return !Fail;
        }
    }

    private sealed class SlowNode(string title, Action onRead, params IMenuNode[] items) : IMenuNode
    {
        public string Title => title;
        public string Shortcut => "";
        public bool IsEnabled => true;
        public bool IsChecked => false;
        public bool IsSeparator => false;
        public bool HasChildren => true;

        public IReadOnlyList<IMenuNode> Children()
        {
            onRead();
            return items;
        }
    }

    private sealed class ThrowingNode : IMenuNode
    {
        public string Title => throw new InvalidOperationException("window closed");
        public string Shortcut => "";
        public bool IsEnabled => true;
        public bool IsChecked => false;
        public bool IsSeparator => false;
        public bool HasChildren => false;
        public IReadOnlyList<IMenuNode> Children() => [];
    }
}
