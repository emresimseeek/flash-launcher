using System.Globalization;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Calendar;

/// <summary>A form field's kind (<c>FlashFieldKind</c>).</summary>
public enum CalendarFieldKind : uint
{
    /// <summary>One line of text.</summary>
    Text = 1,
    /// <summary>Several lines of text.</summary>
    TextArea = 2,
    /// <summary>A number.</summary>
    Number = 3,
    /// <summary>On or off.</summary>
    Toggle = 4,
    /// <summary>One of the field's options.</summary>
    Choice = 5,
    /// <summary>Several of the field's options.</summary>
    Tags = 6,
    /// <summary>A date, with a time of day when the field says so.</summary>
    Date = 7,
    /// <summary>Addresses, one per line, with live suggestions.</summary>
    Recipients = 8,
    /// <summary>Files to attach.</summary>
    Attachments = 9,
    /// <summary>Read-only words.</summary>
    Description = 10,
    /// <summary>A hidden secret.</summary>
    Password = 11,
    /// <summary>Paths picked in a dialog.</summary>
    FilePicker = 12,
}

/// <summary>One field of a <c>native.calendar</c> form.</summary>
/// <param name="FieldNo">The field's number, which page-state records refer to.</param>
/// <param name="Id">The field's id, the key its value is submitted under.</param>
/// <param name="Kind">What the field holds.</param>
/// <param name="Title">The field's label.</param>
/// <param name="Hint">The placeholder or description.</param>
/// <param name="HasTime">Whether a date field also takes a time of day.</param>
/// <param name="Options">A choice field's options as (value, label).</param>
public sealed record CalendarFormField(
    uint FieldNo,
    string Id,
    CalendarFieldKind Kind,
    string Title,
    string Hint,
    bool HasTime,
    IReadOnlyList<(string Value, string Label)> Options);

/// <summary>
/// The core-owned event form (Create, Edit This, Edit All) as the Calendar window shows it: fields read
/// from the page's records, draft values in the core's wire text, and the page state the core sends back
/// (field errors, the submitting flag, attendee suggestions).
/// </summary>
public sealed class CalendarForm(ICoreClient core)
{
    /// <summary>The page owner the core pushes event forms under.</summary>
    public const string Owner = "native.calendar";

    private const uint TitleRecord = 1;
    private const uint SubmitRecord = 2;
    private const uint FieldRecord = 3;
    private const uint OptionRecord = 4;
    private const uint FlagDefaultOn = 8;
    private const uint FlagWithTime = 2;
    private const uint StateError = 1;
    private const uint StateSuggestion = 2;
    private const uint StateSubmitting = 3;
    private const uint NoField = uint.MaxValue;

    private readonly Dictionary<string, string> _values = new(StringComparer.Ordinal);
    private readonly Dictionary<uint, string> _errors = [];
    private readonly Dictionary<uint, List<(string Label, string Value)>> _suggestions = [];
    private List<CalendarFormField> _fields = [];

    /// <summary>The open page's number, or 0 when no form is open.</summary>
    public uint PageNo { get; private set; }

    /// <summary>Whether a form is open.</summary>
    public bool IsOpen => PageNo != 0;

    /// <summary>The form's title.</summary>
    public string Title { get; private set; } = "";

    /// <summary>The submit button's words.</summary>
    public string SubmitTitle { get; private set; } = "";

    /// <summary>The fields in the core's order.</summary>
    public IReadOnlyList<CalendarFormField> Fields => _fields;

    /// <summary>The error that belongs to no one field, or null.</summary>
    public string? FormError { get; private set; }

    /// <summary>Whether the core is writing the submitted form.</summary>
    public bool IsSubmitting { get; private set; }

    /// <summary>A field's draft value in wire text.</summary>
    public string Value(string id) => _values.GetValueOrDefault(id, "");

    /// <summary>A field's error, or null.</summary>
    public string? Error(uint fieldNo) => _errors.GetValueOrDefault(fieldNo);

    /// <summary>A recipients field's live suggestions as (label, address).</summary>
    public IReadOnlyList<(string Label, string Value)> Suggestions(uint fieldNo) =>
        _suggestions.TryGetValue(fieldNo, out var list) ? list : Array.Empty<(string, string)>();

    /// <summary>Reads page <paramref name="pageNo"/>; false when it is not a form the window can show.</summary>
    public bool Open(uint pageNo)
    {
        PagePayload payload;
        try
        {
            payload = core.PageGet(Owner, pageNo);
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar form not read kind={e.Kind}");
            Clear();
            return false;
        }
        if (payload.Info.Kind != PageKind.Form)
        {
            Clear();
            return false;
        }
        Load(payload.Form);
        PageNo = payload.Info.PageNo > 0 ? payload.Info.PageNo : pageNo;
        return true;
    }

    private void Load(IReadOnlyList<FormRecord> records)
    {
        Clear();
        var options = new Dictionary<uint, List<(string, string)>>();
        foreach (var rec in records.Where(r => r.Kind == OptionRecord))
        {
            if (!options.TryGetValue(rec.FieldNo, out var list))
            {
                list = [];
                options[rec.FieldNo] = list;
            }
            list.Add((rec.Id, rec.Title));
        }
        foreach (var rec in records)
        {
            if (rec.Kind == TitleRecord)
            {
                Title = rec.Title;
            }
            else if (rec.Kind == SubmitRecord)
            {
                SubmitTitle = rec.Title;
            }
            else if (rec.Kind == FieldRecord && Enum.IsDefined((CalendarFieldKind)rec.FieldKind))
            {
                var kind = (CalendarFieldKind)rec.FieldKind;
                _fields.Add(new CalendarFormField(
                    rec.FieldNo,
                    rec.Id,
                    kind,
                    rec.Title,
                    rec.Hint,
                    (rec.Flags & FlagWithTime) != 0,
                    options.TryGetValue(rec.FieldNo, out var opts) ? opts : Array.Empty<(string, string)>()));
                _values[rec.Id] = kind == CalendarFieldKind.Toggle ? ((rec.Flags & FlagDefaultOn) != 0 ? "1" : "0") : rec.Value;
            }
        }
    }

    /// <summary>A date field's wire text as a day and a wall-clock time in <paramref name="zone"/>: an RFC 3339
    /// instant, or a bare <c>YYYY-MM-DD</c> day at midnight; null when it is neither.</summary>
    public static (DateOnly Day, TimeOnly Time)? ReadDate(string wire, TimeZoneInfo zone)
    {
        if (DateOnly.TryParseExact(wire.Trim(), "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var day))
        {
            return (day, TimeOnly.MinValue);
        }
        if (CalendarTime.ParseRfc3339(wire) is not { } instant)
        {
            return null;
        }
        var local = TimeZoneInfo.ConvertTime(instant, zone);
        return (DateOnly.FromDateTime(local.DateTime), TimeOnly.FromDateTime(local.DateTime));
    }

    /// <summary>A date field's wire text: the bare day for a field without a time, else the instant the
    /// wall-clock time names in <paramref name="zone"/>.</summary>
    public static string WriteDate(DateOnly day, TimeOnly? time, TimeZoneInfo zone) =>
        time is { } t ? CalendarTime.Rfc3339(CalendarTime.FromWallClock(day, t, zone), zone) : CalendarTime.Ymd(day);

    /// <summary>A recipients field's text with its last, partly typed line replaced by a picked address.</summary>
    public static string WithSuggestion(string text, string address)
    {
        var cut = text.LastIndexOf('\n');
        return string.Concat(cut < 0 ? "" : text[..(cut + 1)], address, "\n");
    }

    /// <summary>The line of a recipients field the user is typing, which suggestions complete.</summary>
    public static string TypedLine(string text)
    {
        var cut = text.LastIndexOf('\n');
        return (cut < 0 ? text : text[(cut + 1)..]).Trim();
    }

    /// <summary>Changes a field's draft value.</summary>
    public void Set(string id, string value)
    {
        if (_fields.Any(f => f.Id == id))
        {
            _values[id] = value;
        }
    }

    /// <summary>Puts a dragged slot into the form: its start and end, and the all-day switch off.</summary>
    public void ApplyTimes(DateTimeOffset start, DateTimeOffset end, TimeZoneInfo zone)
    {
        Set("start", CalendarTime.Rfc3339(start, zone));
        Set("end", CalendarTime.Rfc3339(end, zone));
        Set("all_day", "0");
    }

    /// <summary>The values the core reads: every field but the read-only ones.</summary>
    public IReadOnlyDictionary<string, string> Encoded() =>
        _fields.Where(f => f.Kind != CalendarFieldKind.Description).ToDictionary(f => f.Id, f => Value(f.Id), StringComparer.Ordinal);

    /// <summary>Sends the form; the outcome comes back as page state or a closed page.</summary>
    public void Submit()
    {
        if (!IsOpen)
        {
            return;
        }
        try
        {
            core.FormSubmit(Owner, PageNo, Encoded());
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar form not sent kind={e.Kind}");
            FormError = e.Message;
        }
    }

    /// <summary>Asks for attendee suggestions as the user types.</summary>
    public void Suggest(uint fieldNo, string text)
    {
        if (!IsOpen)
        {
            return;
        }
        try
        {
            core.FormSuggest(Owner, PageNo, fieldNo, text);
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar suggestions not asked kind={e.Kind}");
        }
    }

    /// <summary>Reads the page state again after the core changed it.</summary>
    public void RefreshState()
    {
        if (!IsOpen)
        {
            return;
        }
        try
        {
            ApplyState(core.PageState(Owner, PageNo));
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar form state not read kind={e.Kind}");
        }
    }

    /// <summary>Applies page-state records: errors per field or for the form, suggestions, submitting.</summary>
    public void ApplyState(IReadOnlyList<PageStateRecord> records)
    {
        _errors.Clear();
        _suggestions.Clear();
        FormError = null;
        IsSubmitting = false;
        foreach (var rec in records)
        {
            if (rec.Kind == StateError)
            {
                if (rec.FieldNo == NoField)
                {
                    FormError = rec.Text;
                }
                else
                {
                    _errors[rec.FieldNo] = rec.Text;
                }
            }
            else if (rec.Kind == StateSuggestion)
            {
                if (!_suggestions.TryGetValue(rec.FieldNo, out var list))
                {
                    list = [];
                    _suggestions[rec.FieldNo] = list;
                }
                list.Add((rec.Text, rec.Value));
            }
            else if (rec.Kind == StateSubmitting)
            {
                IsSubmitting = true;
            }
        }
    }

    /// <summary>Closes the page in the core and forgets it here.</summary>
    public void Close()
    {
        if (IsOpen)
        {
            try
            {
                _ = core.PageClose(Owner, PageNo);
            }
            catch (FlashException e)
            {
                AppLog.Info($"calendar form not closed kind={e.Kind}");
            }
        }
        Clear();
    }

    /// <summary>Forgets the form here only, for a page the core already closed or another surface took.</summary>
    public void Clear()
    {
        PageNo = 0;
        Title = "";
        SubmitTitle = "";
        _fields = [];
        _values.Clear();
        _errors.Clear();
        _suggestions.Clear();
        FormError = null;
        IsSubmitting = false;
    }
}
