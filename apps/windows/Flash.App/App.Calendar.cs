using System.Globalization;
using Flash.App.Calendar;
using Flash.App.Settings;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Calendar;
using Flash.Kit.Settings;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>The Calendar window, the routing of the core's calendar forms and messages between the window
/// and the launcher, the tray's Up Next and the meeting notes.</summary>
public partial class App
{
    private readonly CalendarRouter _calendarRouter = new();
    private CalendarWindow? _calendarWindow;
    private CalendarWindowState? _calendarState;

    void IActionPerformers.OpenCalendarWindow(string eventKey) => OpenCalendarWindow(eventKey);

    private void OpenCalendarWindow(string eventKey)
    {
        if (_core is null || _timers is null || _uiState is null)
        {
            return;
        }
        if (_calendarWindow is null || _calendarState is null)
        {
            var clock = new CalendarClock(() => DateTimeOffset.Now, TimeZoneInfo.Local, CultureInfo.CurrentCulture);
            var hooks = new CalendarWindowHooks(
                url => ((IActionPerformers)this).OpenUrl(url),
                (text, done) => ((IActionPerformers)this).CopyText(text, done),
                () => OpenSettingsWindow(),
                OpenMeetingNote,
                CalendarWriteStarted);
            var state = new CalendarWindowState(new CoreClient(_core), clock, _uiState, hooks);
            var window = new CalendarWindow(state, _timers);
            WindowGlue.ApplyAppearance(window.RootElement, Appearance());
            window.Gone += () =>
            {
                _calendarRouter.Forget(CalendarHost.Window);
                _calendarWindow = null;
                _calendarState = null;
            };
            _calendarState = state;
            _calendarWindow = window;
            state.Reload();
            state.RequestRefresh();
        }
        else
        {
            _calendarState.Reload();
        }
        _calendarState.FocusEvent(eventKey);
        _ = WindowGlue.Activate(_calendarWindow);
    }

    private void CloseCalendarWindow() => _calendarWindow?.Close();

    // A form the window asks for replaces any calendar page in the core, so the launcher's copy of one
    // goes first instead of staying on screen with a page the core no longer has.
    private void CalendarWriteStarted(bool isFormWrite)
    {
        _calendarRouter.WriteStarted(CalendarHost.Window);
        if (isFormWrite && _pluginPage is { } page && page.PluginId == CalendarForm.Owner)
        {
            page.CloseAll();
        }
    }

    // The note is found by its dated title, so the same meeting reopens its note instead of making another;
    // the launcher's Flash Notes scope then shows it, as Windows has no notes window.
    private void OpenMeetingNote(CalendarEventRecord ev)
    {
        if (_core is null)
        {
            return;
        }
        var note = CalendarText.MeetingNote(ev, TimeZoneInfo.Local, CultureInfo.CurrentCulture);
        try
        {
            _ = CalendarMeetingNotes.Ensure(new CoreClient(_core), note);
        }
        catch (FlashException e)
        {
            AppLog.Info($"meeting note not saved kind={e.Kind}");
            _calendarState?.ShowMessage(SettingErrors.Text(e));
            return;
        }
        ((IActionHost)this).ShowScope(SearchScope.FlashNotes, openPanel: true, note.Title);
    }

    private bool IsLauncherShown => _controller?.IsVisible == true;

    // The core posts native.calendar pages and messages with no plugin scope open, so they come here
    // instead of the launcher's plugin routing.
    private void OnCalendarAction(FlashAction action)
    {
        var isWindowOpen = _calendarState is not null;
        if (ActionExecutor.PostedPageOf(action, CalendarForm.Owner) is { } pageNo)
        {
            var (target, other) = _calendarRouter.ShowPage(pageNo, isWindowOpen, IsLauncherShown);
            if (other == CalendarHost.Window)
            {
                _calendarState?.ClearDisplayedForm();
            }
            if (target == CalendarHost.Window && _calendarState is not null)
            {
                _calendarState.ShowForm(pageNo);
            }
            else
            {
                ((IActionHost)this).ShowPluginPage(CalendarForm.Owner, pageNo);
            }
            return;
        }
        if (ActionExecutor.PostedMessageOf(action) is { } line)
        {
            if (_calendarRouter.Message(isWindowOpen, IsLauncherShown) == CalendarHost.Window && _calendarState is not null)
            {
                _calendarState.ShowMessage(line);
            }
            else
            {
                _calendarState?.AnswerShownElsewhere();
                ((IActionHost)this).ShowInlineMessage(line);
            }
            return;
        }
        AppLog.Info("calendar action not routed");
    }

    private void OnCalendarPageState(uint pageNo)
    {
        if (_calendarRouter.PageState(_calendarState is not null, IsLauncherShown) == CalendarHost.Window && _calendarState is not null)
        {
            _calendarState.FormStateChanged(pageNo);
        }
        else
        {
            _pluginPage?.RefreshState(CalendarForm.Owner, pageNo);
        }
    }

    // An account the Calendar page added reports its sign-in page and its state here, so the page reloads too.
    private void OnCalendarChanged()
    {
        _calendarState?.Reload();
        _settings?.OnSettingsChanged("calendar");
    }

    // Built each time the tray menu opens, so its countdown is current without a timer.
    private CalendarTrayUpNext? CalendarUpNextSection()
    {
        if (_core is null || ReadSetting(CalendarUpNext.EnabledSetting) is not { } enabled || Toml.Bool(enabled) != true)
        {
            return null;
        }
        var minutes = ReadSetting(CalendarUpNext.UpcomingMinutesSetting) is { } text
            ? CalendarUpNext.UpcomingMinutes(text)
            : CalendarUpNext.DefaultUpcomingMinutes;
        try
        {
            return CalendarUpNext.Section(_core.CalendarEvents(), DateTimeOffset.Now, TimeZoneInfo.Local, minutes);
        }
        catch (FlashException e)
        {
            AppLog.Info($"up next not read kind={e.Kind}");
            return null;
        }
    }

    private void RunCalendarTrayCommand(TrayCommand command, string argument)
    {
        switch (command)
        {
            case TrayCommand.OpenCalendar:
                OpenCalendarWindow(argument);
                break;
            case TrayCommand.JoinMeeting when CalendarEventTraits.SafeHttps(argument) is { } url:
                _ = ((IActionPerformers)this).OpenUrl(url);
                break;
            case TrayCommand.OpenSchedule:
                ((IActionHost)this).ShowScope(SearchScope.Calendar, openPanel: true);
                break;
            case TrayCommand.RefreshCalendars:
                RefreshCalendars();
                break;
            default:
                break;
        }
    }

    private void RefreshCalendars()
    {
        try
        {
            _core?.CalendarRefresh();
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar refresh refused kind={e.Kind}");
        }
    }
}
