using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using Flash.Core;
using Native = Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class CalendarTests
{
    private static void WriteIcloudFixture(string root)
    {
        var icloud = Path.Combine(root, "icloud");
        Directory.CreateDirectory(icloud);
        File.WriteAllText(
            Path.Combine(icloud, "principal.xml"),
            """
            <d:multistatus xmlns:d="DAV:"><d:response><d:propstat><d:prop>
              <d:current-user-principal><d:href>/11/principal/</d:href></d:current-user-principal>
            </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>
            """);
        File.WriteAllText(
            Path.Combine(icloud, "home.xml"),
            """
            <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
              <d:response><d:propstat><d:prop>
                <c:calendar-home-set><d:href>https://caldav.icloud.com/11/calendars/</d:href></c:calendar-home-set>
              </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
            </d:multistatus>
            """);
        File.WriteAllText(
            Path.Combine(icloud, "calendars.xml"),
            """
            <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
              xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">
              <d:response>
                <d:href>/11/calendars/work/</d:href>
                <d:propstat><d:prop>
                  <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
                  <d:displayname>Work</d:displayname>
                  <a:calendar-color>#F59E0BFF</a:calendar-color>
                  <cs:getctag>ctag-cs-1</cs:getctag>
                  <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
              </d:response>
            </d:multistatus>
            """);
        File.WriteAllText(
            Path.Combine(icloud, "report.xml"),
            """
            <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
              <d:response>
                <d:href>/11/calendars/work/sync.ics</d:href>
                <d:propstat><d:prop>
                  <d:getetag>"etag-cs-1"</d:getetag>
                  <c:calendar-data>BEGIN:VCALENDAR
            VERSION:2.0
            BEGIN:VEVENT
            UID:cs-standup
            DTSTART:20261201T100500Z
            DTEND:20261201T103000Z
            SUMMARY:Bridge Standup
            LOCATION:https://teams.microsoft.com/l/meetup-join/19%3ameeting
            END:VEVENT
            END:VCALENDAR</c:calendar-data>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
              </d:response>
            </d:multistatus>
            """);
    }

    [Fact]
    public void CalendarLayoutsAndConstantsMatchNativeSide()
    {
        Assert.Equal(8, Unsafe.SizeOf<Native.FlashCalendarChange>());
        Assert.Equal(56, Unsafe.SizeOf<Native.FlashCalendarAccountRecord>());
        Assert.Equal(40, Unsafe.SizeOf<Native.FlashCalendarRecord>());
        Assert.Equal(120, Unsafe.SizeOf<Native.FlashCalendarEventRecord>());
        Assert.Equal(36, Unsafe.SizeOf<Native.FlashHomeSections>());
        Assert.Equal(Native.NativeMethods.FLASH_CONFIG_FLAG_CALENDAR, (ulong)CoreFeatures.Calendar);
        Assert.Equal(40u, (uint)SearchScope.Calendar);
        Assert.Equal(63u, (uint)FlashActionKind.CalendarTask);
        Assert.Equal(64u, (uint)FlashActionKind.OpenCalendarWindow);
        Assert.Equal(128u, (uint)CalendarEventFlags.Invitation);
        Assert.Equal(256u, (uint)CalendarEventFlags.GuestCanModify);
    }

    [Fact]
    public void CalendarWithoutFeatureThrowsNotFoundWhilePanelShownSucceeds()
    {
        using var scratch = new Scratch("calendar-off");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });
        core.PanelShown();
        var ex = Assert.Throws<FlashException>(() => { _ = core.CalendarAccounts(); });
        Assert.Equal(FlashErrorKind.NotFound, ex.Kind);
    }

    [Fact]
    public async Task CalendarOfflineFixtureSyncsHomeAndScope()
    {
        using var scratch = new Scratch("calendar-e2e");
        var fixtureDir = Path.Combine(scratch.Path, "fixtures");
        var dataDir = Path.Combine(scratch.Path, "data");
        Directory.CreateDirectory(dataDir);
        WriteIcloudFixture(fixtureDir);

        var host = new MemoryHostServices();
        var results = new ConcurrentDictionary<ulong, ResultBlock>();
        var notices = new ConcurrentBag<CalendarNotices>();
        using var core = new Flash.Core.Core(new CoreConfig
        {
            DataDir = dataDir,
            OnEvent = ev =>
            {
                if (ev is CalendarChangedEvent cal)
                {
                    notices.Add(cal.Notices);
                }
                else if (ev is ResultsEvent res)
                {
                    results[res.Block.QueryNo] = res.Block;
                }
            },
            Features = CoreFeatures.Calendar,
            HostServices = host
        });

        TestHooks.SetClock(core, 1_796_119_200_000);
        core.SetLocale("UTC", HourCycle.TwentyFour);
        core.SetSetting("calendar.enabled", "true");
        core.TestSetCalendarSource(fixtureDir);
        core.CalendarAccountAdd(CalendarProvider.Icloud, "ada@icloud.test", "app-pw-value");

        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline && core.CalendarEvents().Count == 0)
        {
            await Task.Delay(25, TestContext.Current.CancellationToken);
        }

        var accounts = core.CalendarAccounts();
        Assert.Single(accounts);
        Assert.Equal(CalendarProvider.Icloud, accounts[0].Provider);
        Assert.Equal(CalendarAccountState.Connected, accounts[0].State);
        Assert.Equal("ada@icloud.test", accounts[0].Address);

        var calendars = core.CalendarList(accounts[0].AccountId);
        Assert.Single(calendars);
        Assert.Equal("Work", calendars[0].Name);
        Assert.Equal("#F59E0B", calendars[0].ColorHex);
        Assert.True(calendars[0].Flags.HasFlag(CalendarFlags.Shown));
        Assert.True(calendars[0].Flags.HasFlag(CalendarFlags.Writable));
        Assert.True(calendars[0].Flags.HasFlag(CalendarFlags.Default));

        Assert.Equal(64u, (uint)RowActionKind.CalendarEditEvent);
        Assert.Equal(65u, (uint)RowActionKind.CalendarEditAll);
        Assert.Equal(66u, (uint)RowActionKind.CalendarDeleteEvent);
        Assert.Equal(67u, (uint)RowActionKind.CalendarDeleteAll);
        Assert.Equal(68u, (uint)RowActionKind.CalendarRespondAccept);
        Assert.Equal(69u, (uint)RowActionKind.CalendarRespondTentative);
        Assert.Equal(70u, (uint)RowActionKind.CalendarRespondDecline);

        core.CalendarEventAction(string.Empty, "create");
        var formPayload = core.PageGet("native.calendar", 1);
        Assert.Equal(PageKind.Form, formPayload.Info.Kind);
        Assert.NotEmpty(formPayload.Form);
        Assert.Equal(0u, core.PageClose("native.calendar", 1));

        var evs = core.CalendarEvents();
        Assert.Single(evs);
        Assert.Equal("Bridge Standup", evs[0].Title);
        Assert.Equal("https://teams.microsoft.com/l/meetup-join/19%3ameeting", evs[0].JoinUrl);

        var (homeBlock, sections) = core.Home();
        using (homeBlock)
        {
            Assert.Equal(1, sections.Upcoming);
            Assert.Equal(300, sections.UpcomingValidSeconds);
        }

        var q = core.Search(string.Empty, SearchScope.Calendar);
        deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline && !results.ContainsKey(q))
        {
            await Task.Delay(20, TestContext.Current.CancellationToken);
        }
        Assert.True(results.TryRemove(q, out var block));
        using (block)
        {
            Assert.Equal(1, block.Count);
            Assert.Equal("Bridge Standup", block.Record(0).Title);
            var action = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.OpenUrl, action.Kind);
            Assert.Equal("https://teams.microsoft.com/l/meetup-join/19%3ameeting", action.Argument);
        }

        core.CalendarSet(accounts[0].AccountId, calendars[0].CalendarId, CalendarFlags.None);
        deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline && core.CalendarEvents().Count > 0)
        {
            await Task.Delay(20, TestContext.Current.CancellationToken);
        }
        Assert.Empty(core.CalendarEvents());

        core.CalendarRefresh();
        core.PanelShown();
        core.CalendarAccountRemove(accounts[0].AccountId);
    }
}
