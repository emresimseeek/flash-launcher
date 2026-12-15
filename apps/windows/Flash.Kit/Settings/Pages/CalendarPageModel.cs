using Flash.Core;
using Flash.Kit.Calendar;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Calendar: the master switch, the Up Next window, the window and refresh shortcuts, and the connected
/// Google and iCloud accounts. Any action that needs the calendar turns it on first, so a click never lands on
/// a switched-off feature. An iCloud password goes straight to the core and is never kept or logged.
/// </summary>
public sealed class CalendarPageModel : PageModel
{
    /// <summary>The sections whose change reloads this model (a CalendarChanged event reloads "calendar" too).</summary>
    public static IReadOnlyList<string> Sections { get; } = ["calendar"];

    /// <summary>The Up Next windows the core accepts, in minutes.</summary>
    public static IReadOnlyList<int> UpcomingChoices { get; } = [0, 2, 5, 10, 15, 30];

    /// <summary>The control the master switch reports under.</summary>
    public const string EnabledControl = "enabled";

    /// <summary>The control the Up Next picker reports under.</summary>
    public const string UpcomingControl = "upcoming";

    /// <summary>The control the window and refresh buttons report under.</summary>
    public const string ActionsControl = "actions";

    /// <summary>The control the account buttons and rows report under.</summary>
    public const string AccountsControl = "accounts";

    /// <summary>The control the iCloud sheet reports under.</summary>
    public const string IcloudControl = "icloud";

    private readonly Action? _openWindow;
    private readonly Action<Uri>? _openUrl;
    // Each sign-in page opens once, however often the accounts reload while it is pending.
    private readonly HashSet<string> _openedSignIns = new(StringComparer.Ordinal);

    /// <summary>A model over the core; <paramref name="openWindow"/> opens the Calendar window, <paramref name="openUrl"/> a sign-in page.</summary>
    public CalendarPageModel(ICoreClient core, Action? openWindow, Action<Uri>? openUrl) : base(core)
    {
        _openWindow = openWindow;
        _openUrl = openUrl;
    }

    /// <summary>Whether the calendar is on.</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Minutes before and after an event starts that Up Next shows it.</summary>
    public int UpcomingMinutes { get; private set; } = CalendarUpNext.DefaultUpcomingMinutes;

    /// <summary>The connected accounts.</summary>
    public IReadOnlyList<CalendarAccountRecord> Accounts { get; private set; } = [];

    /// <summary>The calendars of every account.</summary>
    public IReadOnlyList<CalendarRecord> Calendars { get; private set; } = [];

    /// <inheritdoc />
    public override void Reload()
    {
        IsEnabled = Read(CalendarUpNext.EnabledSetting) is { } on && Toml.Bool(on) == true;
        UpcomingMinutes = Read(CalendarUpNext.UpcomingMinutesSetting) is { } text
            ? CalendarUpNext.UpcomingMinutes(text)
            : CalendarUpNext.DefaultUpcomingMinutes;
        try
        {
            Accounts = Core.CalendarAccounts();
            Calendars = Core.CalendarList();
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar page not read kind={e.Kind}");
            Accounts = [];
            Calendars = [];
        }
        OpenPendingSignIns();
        RaiseChanged();
    }

    /// <summary>Turns the calendar on or off.</summary>
    public void SetEnabled(bool on) => Write(EnabledControl, () => Core.SetSetting(CalendarUpNext.EnabledSetting, on ? "true" : "false"));

    /// <summary>Sets the Up Next window; a value the core would refuse is not sent.</summary>
    public void SetUpcomingMinutes(int minutes)
    {
        if (UpcomingChoices.Contains(minutes))
        {
            _ = Write(UpcomingControl, () => Core.SetSetting(CalendarUpNext.UpcomingMinutesSetting, minutes.ToString(System.Globalization.CultureInfo.InvariantCulture)));
        }
    }

    /// <summary>Opens the Calendar window, turning the calendar on first.</summary>
    public void OpenWindow()
    {
        if (EnsureEnabled())
        {
            _openWindow?.Invoke();
        }
    }

    /// <summary>Syncs every account now, turning the calendar on first.</summary>
    public void RefreshNow()
    {
        if (EnsureEnabled())
        {
            _ = Write(ActionsControl, Core.CalendarRefresh);
        }
    }

    /// <summary>Starts a Google sign-in, turning the calendar on first; the sign-in page opens when the core has it.</summary>
    public void AddGoogle()
    {
        if (EnsureEnabled())
        {
            _ = Write(AccountsControl, () => Core.CalendarAccountAdd(CalendarProvider.Google));
        }
    }

    /// <summary>Turns the calendar on before the iCloud sheet opens; false when it could not be turned on.</summary>
    public bool BeginIcloud()
    {
        SetError(IcloudControl, null);
        return EnsureEnabled();
    }

    /// <summary>Connects an iCloud account with an app-specific password; returns the line the sheet shows, or null when it was sent.</summary>
    public string? AddIcloud(string email, string password)
    {
        var address = email.Trim();
        if (address.Length == 0 || !address.Contains('@', StringComparison.Ordinal) || password.Length == 0)
        {
            return "Enter your Apple Account email and an app-specific password.";
        }
        return Write(IcloudControl, () => Core.CalendarAccountAdd(CalendarProvider.Icloud, address, password))
            ? null
            : ErrorOf(IcloudControl) ?? "Couldn't connect the iCloud account.";
    }

    /// <summary>Disconnects an account and drops its cached events.</summary>
    public void RemoveAccount(ulong accountId) => Write(AccountsControl, () => Core.CalendarAccountRemove(accountId));

    /// <summary>Shows or hides one calendar in Flash, keeping whether it is the default.</summary>
    public void SetCalendarShown(CalendarRecord calendar, bool shown)
    {
        ArgumentNullException.ThrowIfNull(calendar);
        var flags = shown ? CalendarFlags.Shown : CalendarFlags.None;
        if (calendar.Flags.HasFlag(CalendarFlags.Default))
        {
            flags |= CalendarFlags.Default;
        }
        _ = Write(AccountsControl, () => Core.CalendarSet(calendar.AccountId, calendar.CalendarId, flags));
    }

    /// <summary>The calendars of one account.</summary>
    public IEnumerable<CalendarRecord> CalendarsOf(ulong accountId) => Calendars.Where(c => c.AccountId == accountId);

    /// <summary>The provider's name as the page shows it.</summary>
    public static string ProviderName(CalendarProvider provider) => provider switch
    {
        CalendarProvider.Google => "Google Calendar",
        CalendarProvider.Icloud => "iCloud",
        _ => "Calendar",
    };

    /// <summary>The account's state line.</summary>
    public static string StateLine(CalendarAccountRecord account)
    {
        ArgumentNullException.ThrowIfNull(account);
        if (account.StatusLine.Length > 0)
        {
            return account.StatusLine;
        }
        return account.State switch
        {
            CalendarAccountState.Connected => "Connected",
            CalendarAccountState.Authorizing => "Waiting for sign-in in your browser…",
            CalendarAccountState.Checking => "Checking…",
            CalendarAccountState.NeedsPassword => "Needs a new app-specific password",
            _ => "Needs sign-in",
        };
    }

    private bool EnsureEnabled()
    {
        if (!IsEnabled)
        {
            SetEnabled(true);
        }
        return IsEnabled;
    }

    private void OpenPendingSignIns()
    {
        foreach (var account in Accounts)
        {
            if (account.State != CalendarAccountState.Authorizing || account.AuthorizeUrl.Length == 0
                || !Uri.TryCreate(account.AuthorizeUrl, UriKind.Absolute, out var url) || url.Scheme != Uri.UriSchemeHttps
                || !_openedSignIns.Add(account.AuthorizeUrl))
            {
                continue;
            }
            _openUrl?.Invoke(url);
        }
    }
}
