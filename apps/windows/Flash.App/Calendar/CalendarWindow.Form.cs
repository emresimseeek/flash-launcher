using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Calendar;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Calendar;

/// <summary>The core's event form (Create, Edit, a delete question) as a sheet over the window: each
/// field drawn by kind, its draft sent to the state as typed, and the core's page state (errors,
/// suggestions, submitting) drawn in place without rebuilding what the user is typing in.</summary>
internal sealed partial class CalendarWindow
{
    private readonly Grid _sheetHost = new() { Visibility = Visibility.Collapsed };
    private readonly Dictionary<uint, TextBlock> _fieldErrors = [];
    private readonly Dictionary<uint, (TextBox Box, StackPanel List)> _suggestionLists = [];
    private TextBlock? _formError;
    private Button? _submit;
    private uint _shownPage;

    private void BuildSheet()
    {
        Grid.SetRowSpan(_sheetHost, 3);
        _root.At(_sheetHost, 1, 0);
        _root.SizeChanged += (_, _) => FitSheet();
    }

    private void FitSheet()
    {
        if (_sheetHost.Children.Count > 0 && _sheetHost.Children[0] is FrameworkElement sheet)
        {
            sheet.MaxHeight = Math.Max(0, _sheetHost.ActualHeight - FlashTokens.Space.Xl - FlashTokens.Space.Xl);
        }
    }

    private void RenderSheet()
    {
        var form = _state.Form;
        // The grid behind the sheet takes no input while the core waits for the form.
        _body.IsHitTestVisible = !form.IsOpen;
        if (!form.IsOpen)
        {
            _shownPage = 0;
            _sheetHost.Children.Clear();
            _sheetHost.Visibility = Visibility.Collapsed;
            return;
        }
        if (_shownPage != form.PageNo)
        {
            _shownPage = form.PageNo;
            BuildFormSheet(form);
        }
        UpdateFormState(form);
        _sheetHost.Visibility = Visibility.Visible;
    }

    private void BuildFormSheet(CalendarForm form)
    {
        _fieldErrors.Clear();
        _suggestionLists.Clear();
        var fields = new StackPanel { Spacing = FlashTokens.Form.FieldGap };
        var heading = SettingsUi.Text(form.Title, "SettingsHeading");
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        fields.Children.Add(heading);
        foreach (var field in form.Fields)
        {
            fields.Children.Add(FieldView(form, field));
        }
        _formError = SettingsUi.Error(null, "flash.calendar.form.error");
        fields.Children.Add(_formError);
        _submit = SettingsUi.Button(form.SubmitTitle, _state.SubmitForm, primary: true, automationId: "flash.calendar.form.submit");
        ToolTipService.SetToolTip(_submit, $"{form.SubmitTitle} (Ctrl+Enter)");
        var buttons = SettingsUi.Buttons(SettingsUi.Button("Cancel", _state.DismissForm, automationId: "flash.calendar.form.cancel"), _submit);
        buttons.HorizontalAlignment = HorizontalAlignment.Right;
        fields.Children.Add(buttons);
        var sheet = new Border
        {
            Style = SettingsUi.StyleOf("SettingsSheet"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Padding = new Thickness(SettingsLayout.SheetPadding),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new ScrollViewer
            {
                Content = fields,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            },
        };
        AutomationProperties.SetAutomationId(sheet, "flash.calendar.form");
        _sheetHost.Children.Clear();
        _sheetHost.Children.Add(sheet);
        FitSheet();
    }

    private StackPanel FieldView(CalendarForm form, CalendarFormField field)
    {
        var view = new StackPanel { Spacing = FlashTokens.Space.Xs };
        if (field.Kind != CalendarFieldKind.Toggle)
        {
            view.Children.Add(SettingsUi.Text(field.Title, "SettingsBodyMedium"));
        }
        view.Children.Add(Control(form, field));
        if (field.Kind == CalendarFieldKind.Recipients && _suggestionLists.TryGetValue(field.FieldNo, out var suggestions))
        {
            view.Children.Add(suggestions.List);
        }
        var error = SettingsUi.Error(null);
        _fieldErrors[field.FieldNo] = error;
        view.Children.Add(error);
        return view;
    }

    private FrameworkElement Control(CalendarForm form, CalendarFormField field)
    {
        var value = form.Value(field.Id);
        return field.Kind switch
        {
            CalendarFieldKind.Toggle => SettingsUi.Row(field.Title, SettingsUi.Switch(value == "1", field.Title, on => _state.SetFormValue(field.Id, on ? "1" : "0"))),
            CalendarFieldKind.Choice => ChoiceBox(field, value),
            CalendarFieldKind.Date => DateControls(field, value),
            CalendarFieldKind.Description => DescriptionNote(field, value),
            CalendarFieldKind.Password => SecretBox(field, value),
            _ => TextControl(field, value),
        };
    }

    private static TextBlock DescriptionNote(CalendarFormField field, string value)
    {
        var note = SettingsUi.Note(value.Length > 0 ? value : field.Hint);
        note.TextWrapping = TextWrapping.Wrap;
        return note;
    }

    private PasswordBox SecretBox(CalendarFormField field, string value)
    {
        var secret = new PasswordBox { Password = value, PlaceholderText = field.Hint };
        AutomationProperties.SetName(secret, field.Title);
        secret.PasswordChanged += (_, _) => _state.SetFormValue(field.Id, secret.Password);
        return secret;
    }

    private TextBox TextControl(CalendarFormField field, string value)
    {
        var box = SettingsUi.Field(value, field.Hint.Length > 0 ? field.Hint : field.Title);
        AutomationProperties.SetName(box, field.Title);
        if (field.Kind is CalendarFieldKind.TextArea or CalendarFieldKind.Recipients)
        {
            box.AcceptsReturn = true;
            box.TextWrapping = TextWrapping.Wrap;
            box.Height = FlashTokens.Form.TextAreaHeight;
        }
        if (field.Kind == CalendarFieldKind.Recipients)
        {
            _suggestionLists[field.FieldNo] = (box, new StackPanel { Spacing = FlashTokens.Space.Xs });
        }
        box.TextChanged += (_, _) =>
        {
            _state.SetFormValue(field.Id, box.Text);
            if (field.Kind == CalendarFieldKind.Recipients && CalendarForm.TypedLine(box.Text) is { Length: > 0 } typed)
            {
                _state.Form.Suggest(field.FieldNo, typed);
            }
        };
        return box;
    }

    private ComboBox ChoiceBox(CalendarFormField field, string value)
    {
        var box = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch, PlaceholderText = field.Hint };
        AutomationProperties.SetName(box, field.Title);
        foreach (var (_, label) in field.Options)
        {
            box.Items.Add(label);
        }
        var index = -1;
        for (var i = 0; i < field.Options.Count; i++)
        {
            if (field.Options[i].Value == value)
            {
                index = i;
            }
        }
        box.SelectedIndex = index;
        // Subscribed after the first selection, so drawing the value never sends it back.
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex >= 0 && box.SelectedIndex < field.Options.Count)
            {
                _state.SetFormValue(field.Id, field.Options[box.SelectedIndex].Value);
            }
        };
        return box;
    }

    private StackPanel DateControls(CalendarFormField field, string value)
    {
        var zone = _state.Zone;
        var (day, time) = CalendarForm.ReadDate(value, zone) ?? (_state.Today, TimeOnly.MinValue);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        var date = new CalendarDatePicker { Date = new DateTimeOffset(day.ToDateTime(TimeOnly.MinValue)), IsTodayHighlighted = true };
        AutomationProperties.SetName(date, field.Title);
        row.Children.Add(date);
        TimePicker? clock = null;
        if (field.HasTime)
        {
            clock = new TimePicker { ClockIdentifier = "24HourClock", MinuteIncrement = CalendarLayout.SnapMinutes, Time = time.ToTimeSpan() };
            AutomationProperties.SetName(clock, $"{field.Title} time");
            row.Children.Add(clock);
        }
        void Send()
        {
            var picked = date.Date is { } d ? DateOnly.FromDateTime(d.DateTime) : day;
            TimeOnly? at = clock is null ? null : TimeOnly.FromTimeSpan(clock.Time);
            _state.SetFormValue(field.Id, CalendarForm.WriteDate(picked, at, zone));
        }
        date.DateChanged += (_, _) => Send();
        if (clock is not null)
        {
            clock.TimeChanged += (_, _) => Send();
        }
        return row;
    }

    private void UpdateFormState(CalendarForm form)
    {
        foreach (var (fieldNo, line) in _fieldErrors)
        {
            var error = form.Error(fieldNo);
            line.Text = error ?? "";
            line.Visibility = error is null ? Visibility.Collapsed : Visibility.Visible;
        }
        if (_formError is not null)
        {
            _formError.Text = form.FormError ?? "";
            _formError.Visibility = form.FormError is null ? Visibility.Collapsed : Visibility.Visible;
        }
        if (_submit is not null)
        {
            _submit.IsEnabled = !form.IsSubmitting;
            _submit.Content = form.IsSubmitting ? "Saving…" : form.SubmitTitle;
        }
        foreach (var (fieldNo, (box, list)) in _suggestionLists)
        {
            list.Children.Clear();
            foreach (var (label, address) in form.Suggestions(fieldNo).Take((int)FlashTokens.Form.SuggestionRows))
            {
                var pick = SettingsUi.Link(label == address || label.Length == 0 ? address : $"{label} <{address}>", () =>
                {
                    box.Text = CalendarForm.WithSuggestion(box.Text, address);
                    box.SelectionStart = box.Text.Length;
                    _ = box.Focus(FocusState.Keyboard);
                });
                list.Children.Add(pick);
            }
        }
    }
}
