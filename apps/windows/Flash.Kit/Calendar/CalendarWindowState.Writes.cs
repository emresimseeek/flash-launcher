using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Calendar;

/// <summary>The window's writes: every one goes through the core's event action, whose forms come back as
/// <c>native.calendar</c> pages and whose outcome comes back as a message or a calendar change.</summary>
public sealed partial class CalendarWindowState
{
    // Times waiting for the form the write that armed them opens. Every other write, a message instead of
    // a form, or a form the window gives up drops them, so they can never land in another event's form.
    private PendingTimes? _pendingTimes;

    private sealed record PendingTimes(string ItemKey, DateTimeOffset Start, DateTimeOffset End, bool IsAutoSubmit);

    /// <summary>Opens the core's Create Event form with its own default times.</summary>
    public void OpenCreate() => StartWrite("", "create", "Connect a writable calendar first.", null);

    /// <summary>Opens the Create Event form filled with a dragged slot.</summary>
    public void OpenCreate(DateTimeOffset start, DateTimeOffset end) =>
        StartWrite("", "create", "Connect a writable calendar first.", new PendingTimes("", start, end, false));

    /// <summary>Moves an event's end through the edit form. A single event saves at once; an instance of a
    /// series keeps the form open, so the change is seen before it is saved. Either way the core's edit op
    /// changes only this occurrence.</summary>
    public void Resize(CalendarEventRecord ev, DateTimeOffset newEnd)
    {
        var start = DateTimeOffset.FromUnixTimeSeconds(ev.StartSeconds);
        if (!ev.CanEdit() || ev.IsAllDay() || newEnd <= start)
        {
            return;
        }
        StartWrite(ev.ItemKey, "edit", "Could not resize this event.", new PendingTimes(ev.ItemKey, start, newEnd, !ev.IsRecurring()));
    }

    /// <summary>Opens Edit Event, or Edit All Events for the whole series.</summary>
    public void OpenEdit(CalendarEventRecord ev, bool isWholeSeries) =>
        StartWrite(ev.ItemKey, isWholeSeries ? "edit-all" : "edit", "Could not edit this event.", null);

    /// <summary>Deletes or cancels an event; <paramref name="isConfirmed"/> when the window already asked.</summary>
    public void Delete(CalendarEventRecord ev, bool isWholeSeries, bool isConfirmed) =>
        StartWrite(ev.ItemKey, CalendarEventTraits.DeleteOp(isWholeSeries, isConfirmed), "Could not delete this event.", null);

    /// <summary>Answers an invitation.</summary>
    public void Respond(CalendarEventRecord ev, CalendarResponse response)
    {
        var op = CalendarEventTraits.RespondOp(response);
        if (op.Length == 0 || IsFormBlocking())
        {
            return;
        }
        _pendingTimes = null;
        _hooks.WriteStarted(false);
        try
        {
            _core.CalendarEventAction(ev.ItemKey, op);
            ClearStatusQuietly();
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar answer refused kind={e.Kind}");
            StatusMessage = "Could not update invitation response.";
        }
        Notify();
    }

    // The selection goes first: the inspector would otherwise show an event the write is about to change.
    private void StartWrite(string itemKey, string op, string failure, PendingTimes? times)
    {
        if (IsFormBlocking())
        {
            return;
        }
        SelectedKey = null;
        _pendingTimes = times;
        _hooks.WriteStarted(OpensForm(op));
        try
        {
            _core.CalendarEventAction(itemKey, op);
            ClearStatusQuietly();
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar write refused kind={e.Kind}");
            _pendingTimes = null;
            StatusMessage = failure;
            _isLoadError = false;
        }
        Notify();
    }

    // A second write would replace the open form in the core and lose what the user typed there.
    private bool IsFormBlocking()
    {
        if (!Form.IsOpen)
        {
            return false;
        }
        StatusMessage = "Save or close the open form first.";
        _isLoadError = false;
        Notify();
        return true;
    }

    // The ops whose answer may be a form page; the core closes any calendar page it had open before it
    // pushes one.
    private static bool OpensForm(string op) => op is "create" or "edit" or "edit-all" or "delete" or "delete-all";

    private void ClearStatusQuietly()
    {
        StatusMessage = null;
        _isLoadError = false;
    }

    /// <summary>Opens an event's join link; a link the shell refused says so on the status line.</summary>
    public bool Join(CalendarEventRecord ev) => OpenLink(ev.JoinUrl, "Could not open the meeting link.");

    /// <summary>Opens an event in its provider's web calendar.</summary>
    public bool OpenInBrowser(CalendarEventRecord ev) => OpenLink(ev.WebUrl, "Could not open the event in the browser.");

    private bool OpenLink(string link, string failure)
    {
        if (CalendarEventTraits.SafeHttps(link) is { } url && _hooks.OpenUrl(url))
        {
            return true;
        }
        ShowMessage(failure);
        return false;
    }

    /// <summary>Copies the join link.</summary>
    public void CopyLink(CalendarEventRecord ev)
    {
        if (ev.JoinUrl.Length > 0)
        {
            Copy(ev.JoinUrl);
        }
    }

    /// <summary>Copies the event's details as text.</summary>
    public void CopyDetails(CalendarEventRecord ev) => Copy(CalendarText.Details(ev, _clock.Zone, _clock.Culture));

    // The clipboard answers later, on the UI thread, with a failure line or null.
    private void Copy(string text) => _hooks.CopyText(text, failure =>
    {
        if (failure is not null)
        {
            ShowMessage(failure);
        }
    });

    /// <summary>Opens or creates the event's meeting note.</summary>
    public void OpenMeetingNote(CalendarEventRecord ev) => _hooks.OpenMeetingNote(ev);

    /// <summary>Opens the settings window.</summary>
    public void OpenSettings() => _hooks.OpenSettings();

    /// <summary>Shows the core's page <paramref name="pageNo"/> as the form sheet, or closes the sheet for
    /// page 0. A dragged slot is put into a new form; a resize of a single event submits at once.</summary>
    public void ShowForm(uint pageNo)
    {
        if (pageNo == 0 || !Form.Open(pageNo))
        {
            _pendingTimes = null;
            Form.Clear();
            Notify();
            return;
        }
        SelectedKey = null;
        if (_pendingTimes is { } times)
        {
            _pendingTimes = null;
            Form.ApplyTimes(times.Start, times.End, _clock.Zone);
            if (times.IsAutoSubmit)
            {
                Form.Submit();
            }
        }
        Notify();
    }

    /// <summary>Reads the open form's state again after the core changed it.</summary>
    public void FormStateChanged(uint pageNo)
    {
        if (Form.PageNo != pageNo)
        {
            return;
        }
        Form.RefreshState();
        Notify();
    }

    /// <summary>Shows the core's write message (<c>Event created</c>, <c>Event deleted</c>).</summary>
    public void ShowMessage(string message)
    {
        _pendingTimes = null;
        StatusMessage = message;
        _isLoadError = false;
        Notify();
    }

    /// <summary>Sends the open form.</summary>
    public void SubmitForm()
    {
        Form.Submit();
        Notify();
    }

    /// <summary>Changes a form field's draft value.</summary>
    public void SetFormValue(string id, string value) => Form.Set(id, value);

    /// <summary>Closes the form and its page in the core.</summary>
    public void DismissForm()
    {
        Form.Close();
        _pendingTimes = null;
        Notify();
    }

    /// <summary>The launcher showed the answer to a write (its message); times waiting for a form here
    /// belong to nothing now.</summary>
    public void AnswerShownElsewhere() => _pendingTimes = null;

    /// <summary>Drops the form here only, when the launcher took the page over.</summary>
    public void ClearDisplayedForm()
    {
        _pendingTimes = null;
        Form.Clear();
        Notify();
    }

    // A calendar change can remove the event a resize is waiting on; its times then belong to nothing.
    private void DropPendingForMissingEvent()
    {
        if (_pendingTimes is { ItemKey.Length: > 0 } times && !Events.Any(e => e.ItemKey == times.ItemKey))
        {
            _pendingTimes = null;
        }
    }
}
