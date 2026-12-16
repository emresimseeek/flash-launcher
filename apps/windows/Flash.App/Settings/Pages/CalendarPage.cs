using System.Globalization;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Calendar: the master switch and Up Next window, the window and refresh shortcuts, and the Google and
/// iCloud accounts with their calendars. Built in code from the page model; every look comes from the
/// settings styles and tokens.
/// </summary>
internal sealed partial class CalendarPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly CalendarPageModel _model;
    private readonly StackPanel _body = new();

    public CalendarPage(SettingsPageHost host, CalendarPageModel model)
    {
        _host = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();
        var generalHeading = Heading("General");
        generalHeading.Margin = new Thickness(0, 0, 0, SettingsLayout.HeadingGap);
        _body.Children.Add(generalHeading);
        _body.Children.Add(GeneralCard());
        _body.Children.Add(Heading("Accounts"));
        _body.Children.Add(AddCard());
        foreach (var account in _model.Accounts)
        {
            var card = AccountCard(account);
            if (card is FrameworkElement fe)
            {
                fe.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
            }
            _body.Children.Add(card);
        }
    }

    private UIElement GeneralCard()
    {
        var minutes = CalendarPageModel.UpcomingChoices
            .Select(m => (m.ToString(CultureInfo.InvariantCulture), m == 0 ? "Off" : $"{m} min"))
            .ToList();
        return Card(
            Row("Enable Calendar in Flash", Switch(_model.IsEnabled, "Enable Calendar in Flash", _model.SetEnabled, "flash.settings.calendar.enabled"),
                _model.ErrorOf(CalendarPageModel.EnabledControl) is { } e ? Error(e) : Note("Your next meeting, My Schedule and the Calendar window.")),
            Row("Show in Up Next", Choices("calendarUpcoming", minutes, _model.UpcomingMinutes.ToString(CultureInfo.InvariantCulture),
                v => _model.SetUpcomingMinutes(int.Parse(v, CultureInfo.InvariantCulture)), "flash.settings.calendar.upcoming"),
                _model.ErrorOf(CalendarPageModel.UpcomingControl) is { } u ? Error(u) : Note("How long before and after it starts an event stays in Up Next.")),
            Row("Calendar window", Buttons(
                    Button("Open Calendar Window", _model.OpenWindow, primary: true, automationId: "flash.settings.calendar.open"),
                    Button("Refresh Now", _model.RefreshNow, automationId: "flash.settings.calendar.refresh")),
                Error(_model.ErrorOf(CalendarPageModel.ActionsControl))));
    }

    private UIElement AddCard() => Card(
        Row("Add an account", Buttons(
                Button("Add Google Calendar", _model.AddGoogle, automationId: "flash.settings.calendar.add-google"),
                Button("Add iCloud…", OpenIcloudSheet, automationId: "flash.settings.calendar.add-icloud")),
            _model.ErrorOf(CalendarPageModel.AccountsControl) is { } e
                ? Error(e)
                : Note(_model.Accounts.Count == 0
                    ? "No accounts yet. Google opens its sign-in page in your browser; iCloud needs an app-specific password."
                    : "Google opens its sign-in page in your browser; iCloud needs an app-specific password.")));

    private UIElement AccountCard(CalendarAccountRecord account)
    {
        var id = account.AccountId.ToString(CultureInfo.InvariantCulture);
        var rows = new List<UIElement>
        {
            Row(account.Address.Length > 0 ? account.Address : CalendarPageModel.ProviderName(account.Provider),
                Buttons(
                    Button("Refresh", _model.RefreshNow, automationId: $"flash.settings.calendar.account.{id}.refresh"),
                    Button("Disconnect", () => _model.RemoveAccount(account.AccountId), automationId: $"flash.settings.calendar.account.{id}.remove")),
                Note($"{CalendarPageModel.ProviderName(account.Provider)} · {CalendarPageModel.StateLine(account)}")),
        };
        foreach (var calendar in _model.CalendarsOf(account.AccountId))
        {
            var calendarId = calendar.CalendarId.ToString(CultureInfo.InvariantCulture);
            var name = calendar.Name.Length > 0 ? calendar.Name : "Calendar";
            rows.Add(Row(name, Switch(calendar.Flags.HasFlag(CalendarFlags.Shown), $"Show {name}", on => _model.SetCalendarShown(calendar, on),
                $"flash.settings.calendar.account.{id}.calendar.{calendarId}"),
                calendar.Flags.HasFlag(CalendarFlags.Default) ? Note("New events go here.") : null));
        }
        return Card(rows.ToArray());
    }

    // The password leaves the field for the core at once and the field is cleared whatever the answer.
    private void OpenIcloudSheet()
    {
        if (!_model.BeginIcloud())
        {
            return;
        }
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text("Add iCloud Calendar", "SettingsHeading"));
        sheet.Children.Add(Note("Use your Apple Account email and an app-specific password made at account.apple.com, never your Apple Account password."));
        var email = Field("", "Apple Account email", "flash.settings.calendar.icloud-email");
        AutomationProperties.SetName(email, "Apple Account email");
        var password = new PasswordBox
        {
            PlaceholderText = "App-specific password",
            MinWidth = FlashTokens.Settings.ControlMinWidth,
            Height = FlashTokens.Settings.ControlHeight,
            VerticalAlignment = VerticalAlignment.Center,
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetAutomationId(password, "flash.settings.calendar.icloud-password");
        AutomationProperties.SetName(password, "App-specific password");
        var error = Error(null, "flash.settings.calendar.icloud-error");
        sheet.Children.Add(email);
        sheet.Children.Add(password);
        sheet.Children.Add(error);
        sheet.Children.Add(Buttons(
            Button("Connect", () =>
            {
                var secret = password.Password;
                password.Password = "";
                if (_model.AddIcloud(email.Text, secret) is { } line)
                {
                    error.Text = line;
                    error.Visibility = Visibility.Visible;
                    return;
                }
                _host.CloseSheet();
            }, primary: true, automationId: "flash.settings.calendar.icloud-connect"),
            Button("Cancel", () =>
            {
                password.Password = "";
                _host.CloseSheet();
            }, automationId: "flash.settings.calendar.icloud-cancel")));
        _ = _host.OpenSheet(sheet);
    }
}
