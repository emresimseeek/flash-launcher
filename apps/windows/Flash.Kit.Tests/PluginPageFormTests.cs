using System.Collections.Concurrent;
using System.Globalization;
using System.Reflection;
using Flash.Core;
using Flash.Kit.Plugins;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>A pushed form page as the launcher reads it: field kinds and records from the core's record
/// kinds, page-state errors and suggestions by their own kinds, and only fields seeded and submitted.</summary>
public sealed class PluginPageFormTests
{
    private const uint NoField = uint.MaxValue;

    // The records a form page lists, in the core's order: title, submit words, then each field followed
    // by its option records.
    private static readonly FormRecord[] _records =
    [
        new(1, 0, 0, 0, 0, "", "Create Thing", "", ""),
        new(2, 0, 0, 0, 0, "", "Create", "", ""),
        new(3, 1, 1, 0, 0, "title", "Title", "", "Name it"),
        new(3, 3, 0, 1, 0, "count", "Count", "2", ""),
        new(3, 11, 0, 2, 0, "token", "Token", "", ""),
        new(3, 5, 0, 3, 0, "repeat", "Repeat", "never", ""),
        new(4, 5, 8, 3, 0, "never", "Never", "", ""),
        new(4, 5, 0, 3, 0, "daily", "Every Day", "", ""),
        new(3, 4, 8, 4, 0, "all_day", "All Day", "1", ""),
        new(3, 6, 0, 5, 0, "labels", "Labels", "red", ""),
        new(4, 6, 8, 5, 0, "red", "Red", "", ""),
        new(4, 6, 0, 5, 0, "blue", "Blue", "", ""),
        new(3, 7, 2, 6, 0, "start", "Start", "2026-12-10T09:00:00Z", ""),
        new(3, 10, 0, 7, 0, "about", "About", "Read me.", ""),
    ];

    // A core holding one form page, its live state, and the last values submitted. Built as a proxy so
    // these tests need no shared fake: every other call fails loudly.
    public class FormPageCore : DispatchProxy
    {
        public IReadOnlyList<PageStateRecord> State { get; set; } = [];

        public Dictionary<string, string>? SubmittedValues { get; private set; }

        public static (ICoreClient Client, FormPageCore Core) New()
        {
            var client = Create<ICoreClient, FormPageCore>();
            return (client, (FormPageCore)(object)client);
        }

        protected override object? Invoke(MethodInfo? targetMethod, object?[]? args)
        {
            switch (targetMethod?.Name)
            {
                case nameof(ICoreClient.PageGet):
                    return new PagePayload(new PageInfo(PageKind.Form, 1, 1, false, 0), [], _records);
                case nameof(ICoreClient.PageActions):
                    return Array.Empty<RowAction>();
                case nameof(ICoreClient.PageState):
                    return State;
                case nameof(ICoreClient.PageClose):
                    return 0u;
                case nameof(ICoreClient.FormSubmit):
                    SubmittedValues = new Dictionary<string, string>((IReadOnlyDictionary<string, string>)args![2]!, StringComparer.Ordinal);
                    return null;
                default:
                    throw new NotSupportedException(targetMethod?.Name);
            }
        }
    }

    private static (PluginPageModel Model, FormPageCore Core) OpenForm(IReadOnlyList<PageStateRecord>? state = null)
    {
        var (client, core) = FormPageCore.New();
        core.State = state ?? [];
        var model = new PluginPageModel(client);
        model.Open("acme/forms", 1);
        return (model, core);
    }

    [Fact]
    public void FieldKindsComeFromTheCoresFieldKindAndOptionsFoldIntoTheirField()
    {
        var (model, _) = OpenForm();

        Assert.Equal("Create Thing", model.FormTitle);
        Assert.Equal("Create", model.SubmitTitle);
        Assert.Equal(
            [PageFieldKind.Text, PageFieldKind.Number, PageFieldKind.Password, PageFieldKind.Choice, PageFieldKind.Toggle, PageFieldKind.Tags, PageFieldKind.Date, PageFieldKind.Description],
            model.Fields.Select(f => f.Kind));
        // A secret is kind 11 and a number kind 3: neither is read by position as the other.
        Assert.Equal(PageFieldKind.Password, model.Fields.Single(f => f.Id == "token").Kind);
        Assert.Equal(PageFieldKind.Number, model.Fields.Single(f => f.Id == "count").Kind);
        // Option records are never fields of their own.
        Assert.DoesNotContain(model.Fields, f => f.Id is "never" or "daily" or "red" or "blue");
        Assert.Equal([("never", "Never"), ("daily", "Every Day")], model.Fields.Single(f => f.Id == "repeat").Options);
        Assert.Equal([("red", "Red"), ("blue", "Blue")], model.Fields.Single(f => f.Id == "labels").Options);
        Assert.False(model.Fields.Single(f => f.Id == "about").IsInput);
    }

    [Fact]
    public void PageStateKindsAreErrorsSuggestionsAndSubmittingByTheirOwnNumbers()
    {
        var (model, _) = OpenForm(
        [
            new PageStateRecord(1, 0, "Required", ""),
            new PageStateRecord(1, NoField, "The server said no", ""),
            new PageStateRecord(2, 0, "Ada", "ada@example.test"),
            new PageStateRecord(2, 0, "", "bob@example.test"),
        ]);

        Assert.Equal("Required", model.FieldError(0));
        Assert.Null(model.FieldError(1));
        Assert.Equal("The server said no", model.ErrorLine);
        Assert.Equal([("Ada", "ada@example.test"), ("", "bob@example.test")], model.Suggestions(0));
        Assert.False(model.IsSubmitting);
        Assert.Null(model.StatusLine);

        // A suggestion is never an error, and an error for a field the form does not have is the form's.
        var (other, core) = OpenForm([new PageStateRecord(2, 0, "Ada", "ada@example.test"), new PageStateRecord(1, 42, "Stale", "")]);
        Assert.Equal("Stale", other.ErrorLine);
        Assert.Null(other.FieldError(0));

        core.State = [new PageStateRecord(3, NoField, "", "")];
        other.RefreshState("acme/forms", 1);
        Assert.True(other.IsSubmitting);
        Assert.Equal(PluginPageModel.SendingLine, other.StatusLine);
        Assert.Null(other.ErrorLine);
        Assert.Empty(other.Suggestions(0));
    }

    [Fact]
    public void OnlyInputFieldsAreSeededAndSubmitted()
    {
        var (model, core) = OpenForm();

        Assert.Equal(
            ["title", "count", "token", "repeat", "all_day", "labels", "start"],
            model.FormValues.Keys);
        Assert.Equal("never", model.FormValues["repeat"]);
        Assert.Equal("1", model.FormValues["all_day"]);

        model.SetFormValue("title", "Plan");
        model.SetFormValue("not-a-field", "x");
        Assert.True(model.SubmitForm());
        Assert.Equal(["all_day", "count", "labels", "repeat", "start", "title", "token"], core.SubmittedValues!.Keys.Order(StringComparer.Ordinal));
        Assert.Equal("Plan", core.SubmittedValues["title"]);
    }

    [Fact]
    public void PickedSuggestionReplacesTheTypedLine()
    {
        Assert.Equal("ada@example.test\n", PluginPageModel.WithSuggestion("ad", "ada@example.test"));
        Assert.Equal("bob@example.test\nada@example.test\n", PluginPageModel.WithSuggestion("bob@example.test\nad", "ada@example.test"));
    }

    // The core's own Create and Edit Event forms, opened in the launcher: a submit is no longer refused for
    // keys that are not fields, and every seeded value passes the core's checks. An empty title first proves
    // the other values are accepted (only that field is refused); a real title then completes the write through
    // the core's offline fixture transport, which logs each request instead of reaching a provider.
    [Fact]
    public async Task CoreCalendarFormsSubmitFromTheLauncher()
    {
        using var scratch = new Scratch("page-form-calendar");
        var fixtures = Path.Combine(scratch.Path, "fixtures");
        var google = Path.Combine(fixtures, "google");
        Directory.CreateDirectory(google);
        File.WriteAllText(
            Path.Combine(google, "calendarList.json"),
            """{"items":[{"id":"owner@example.test","summary":"Work","accessRole":"owner","primary":true,"selected":true}]}""");
        var start = DateTimeOffset.UtcNow.AddHours(2).ToString("yyyy-MM-dd'T'HH:00:00'Z'", CultureInfo.InvariantCulture);
        var end = DateTimeOffset.UtcNow.AddHours(3).ToString("yyyy-MM-dd'T'HH:00:00'Z'", CultureInfo.InvariantCulture);
        File.WriteAllText(
            Path.Combine(google, "events.json"),
            $$$"""{"items":[{"id":"ev1","summary":"Demo","start":{"dateTime":"{{{start}}}"},"end":{"dateTime":"{{{end}}}"},"organizer":{"self":true}}]}""");
        var data = Path.Combine(scratch.Path, "data");
        Directory.CreateDirectory(data);
        var pages = new ConcurrentQueue<uint>();
        var messages = new ConcurrentQueue<string>();
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = data,
            OnEvent = ev =>
            {
                if (ev is PluginActionEvent { Plugin: "native.calendar", Action: { Kind: FlashActionKind.ShowPage } action }
                    && uint.TryParse(action.Argument.AsSpan(action.Argument.IndexOf('\n') + 1), out var pageNo) && pageNo > 0)
                {
                    pages.Enqueue(pageNo);
                }
                else if (ev is PluginActionEvent { Plugin: "native.calendar", Action: { Kind: FlashActionKind.ShowMessage } message })
                {
                    messages.Enqueue(message.Argument);
                }
            },
            Features = CoreFeatures.Calendar,
        });
        core.SetSetting("calendar.enabled", "true");
        core.TestSetCalendarSource(fixtures);
        core.CalendarAccountAdd(CalendarProvider.Google);
        await Until(() => core.CalendarList().Count == 1 && core.CalendarEvents().Count == 1);
        var model = new PluginPageModel(new CoreClient(core));

        core.CalendarEventAction("", "create");
        SubmitsWithOnlyTheTitleRefused(model, await NextPage(pages));
        Assert.NotEmpty(model.Fields.Single(f => f.Id == "calendar").Options);
        await SubmitsAndWrites(model, messages, "Launch review", "Event created");
        model.CloseAll();
        var writes = Path.Combine(fixtures, "writes.log");
        Assert.Contains("google POST events", File.ReadAllText(writes), StringComparison.Ordinal);

        var key = core.CalendarEvents().Single(e => e.Title == "Demo").ItemKey;
        core.CalendarEventAction(key, "edit");
        var editPage = await NextPage(pages);
        model.Open("native.calendar", editPage);
        Assert.Equal("Demo", model.FormValues["title"]);
        model.SetFormValue("title", "");
        SubmitsWithOnlyTheTitleRefused(model, editPage);
        await SubmitsAndWrites(model, messages, "Demo moved", "Event saved");
        model.CloseAll();
        Assert.Equal(2, File.ReadAllLines(writes).Count(line => line.StartsWith("google ", StringComparison.Ordinal)));
    }

    private static async Task SubmitsAndWrites(PluginPageModel model, ConcurrentQueue<string> messages, string title, string done)
    {
        model.SetFormValue("title", title);
        Assert.True(model.SubmitForm());
        Assert.Null(model.ErrorLine);
        Assert.All(model.Fields, f => Assert.Null(model.FieldError(f.FieldNo)));
        await Until(() => messages.Contains(done));
    }

    private static void SubmitsWithOnlyTheTitleRefused(PluginPageModel model, uint pageNo)
    {
        if (!model.IsOpen)
        {
            model.Open("native.calendar", pageNo);
        }
        Assert.True(model.IsOpen);
        Assert.Equal(model.Fields.Where(f => f.IsInput).Select(f => f.Id), model.FormValues.Keys);
        var title = model.Fields.Single(f => f.Id == "title");
        model.SetFormValue("title", "");
        Assert.True(model.SubmitForm());
        Assert.Null(model.ErrorLine);
        Assert.NotNull(model.FieldError(title.FieldNo));
        Assert.All(model.Fields.Where(f => f.FieldNo != title.FieldNo), f => Assert.Null(model.FieldError(f.FieldNo)));
    }

    private static async Task<uint> NextPage(ConcurrentQueue<uint> pages)
    {
        uint pageNo = 0;
        await Until(() => pages.TryDequeue(out pageNo));
        return pageNo;
    }

    private static async Task Until(Func<bool> isDone)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (!isDone())
        {
            Assert.True(DateTime.UtcNow < deadline, "the core did not answer in time");
            await Task.Delay(20, TestContext.Current.CancellationToken);
        }
    }
}
