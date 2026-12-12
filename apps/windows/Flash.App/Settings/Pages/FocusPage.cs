using System.Globalization;
using Flash.Kit.Focus;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Focus: the running session (start, pause or resume, snooze, add time, complete), the defaults, what starts
/// with a session, the categories with their editor, and the JSON export and import. Built in code from the page
/// model; every look comes from the settings styles and tokens.
/// </summary>
internal sealed partial class FocusPage : UserControl
{
    private readonly FocusPageModel _model;
    private readonly StackPanel _body = new();
    private readonly Border _session = new();
    private int _selected;
    private string _transfer = "";

    public FocusPage(SettingsPageHost host, FocusPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        // The countdown moves every second: only the session card is redrawn, so a category being typed survives.
        model.SessionChanged += () => DispatcherQueue.TryEnqueue(() => _session.Child = SessionCard());
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();
        _body.Children.Add(Title("Focus"));
        _body.Children.Add(Heading("Session"));
        _session.Child = SessionCard();
        _body.Children.Add(_session);
        _body.Children.Add(Heading("Defaults"));
        _body.Children.Add(DefaultsCard());
        _body.Children.Add(Heading("Start with Focus"));
        _body.Children.Add(Card(
            Row("Focus Dimmer", Switch(_model.PairDimmer, "Focus Dimmer", _model.SetPairDimmer, "flash.settings.focus.pairDimmer")),
            Row("Ambient Noise", Switch(_model.PairAmbient, "Ambient Noise", _model.SetPairAmbient, "flash.settings.focus.pairAmbient")),
            Row("Floating Timer", Switch(_model.PairPomodoro, "Floating Timer", _model.SetPairPomodoro, "flash.settings.focus.pairTimer"),
                _model.ErrorOf("pair") is { } e ? Error(e) : Note("Only what Focus turned on is turned off when the session ends."))));
        _body.Children.Add(Heading("Categories"));
        _body.Children.Add(CategoriesCard());
        _body.Children.Add(Heading("Import and export"));
        _body.Children.Add(TransferCard());
    }

    private UIElement SessionCard()
    {
        var state = _model.State;
        if (!state.IsRunning)
        {
            var category = Selected();
            return Card(Row(category is null ? "No session running" : $"Start with {category.Name}",
                Button("Start Focus", () => _model.Start(category?.Id), primary: true, automationId: "flash.settings.focus.start"),
                Note(_model.SessionLine ?? "Pick a category below; the session runs for the default length.")));
        }
        var buttons = new List<UIElement>
        {
            Button(state.Status == FocusStatus.Paused ? "Resume" : "Pause", _model.PauseOrResume, automationId: "flash.settings.focus.pause"),
        };
        if (state.CanSnooze && state.Status != FocusStatus.Paused)
        {
            buttons.Add(Button("Snooze", _model.Snooze, automationId: "flash.settings.focus.snooze"));
        }
        buttons.Add(Button("+5 min", () => _model.AddMinutes(5), automationId: "flash.settings.focus.extend"));
        buttons.Add(Button("Complete", _model.Complete, primary: true, automationId: "flash.settings.focus.complete"));
        return Card(Row(state.StatusTitle, Buttons(buttons.ToArray()), Note(_model.SessionLine ?? state.StatusSubtitle)));
    }

    private UIElement DefaultsCard()
    {
        var minutes = _model.DurationChoices.Select(m => (m.ToString(CultureInfo.InvariantCulture), $"{m} min")).ToList();
        return Card(
            Row("Session length", Choices("focusDuration", minutes, _model.DefaultDuration.ToString(CultureInfo.InvariantCulture),
                v => _model.SetDefaultDuration(int.Parse(v, CultureInfo.InvariantCulture)), "flash.settings.focus.duration"), Error(_model.ErrorOf("duration"))),
            Row("Mode", Choices("focusMode", FocusValues.Modes, _model.DefaultMode, _model.SetDefaultMode, "flash.settings.focus.mode"),
                _model.ErrorOf("mode") is { } m ? Error(m) : Note("Allow only keeps Flash and Windows itself usable besides the listed apps.")),
            Row("Snooze", Choices("focusSnooze", FocusValues.SnoozePolicies, _model.SnoozePolicy, _model.SetSnoozePolicy, "flash.settings.focus.snooze-policy"),
                Error(_model.ErrorOf("snooze"))),
            Row("Reopen closed apps", Switch(_model.RestoreApps, "Reopen closed apps", _model.SetRestoreApps, "flash.settings.focus.restore"),
                _model.ErrorOf("restore") is { } r ? Error(r) : Note("Apps Focus asked to close open again when the session ends. Focus never force-quits an app.")),
            Row("Countdown in the tray", Switch(_model.TrayCountdown, "Countdown in the tray", _model.SetTrayCountdown, "flash.settings.focus.tray"),
                Error(_model.ErrorOf("tray"))));
    }

    private UIElement CategoriesCard()
    {
        var categories = _model.Categories;
        _selected = Math.Clamp(_selected, 0, Math.Max(categories.Count - 1, 0));
        var current = Selected();
        var list = List(categories.Count, i => (categories[i].Name, ModeCaption(categories[i]), false), "flash.settings.focus.categories");
        if (categories.Count > 0)
        {
            list.SelectedIndex = _selected;
        }
        list.SelectionChanged += (_, _) =>
        {
            if (list.SelectedIndex >= 0 && list.SelectedIndex != _selected)
            {
                _selected = list.SelectedIndex;
                Build();
            }
        };

        var name = Field(current?.Name ?? "", "Category name", "flash.settings.focus.category-name");
        var mode = current?.Mode ?? FocusValues.Block;
        var modes = Choices("focusCategoryMode", FocusValues.Modes, mode, _ => { }, "flash.settings.focus.category-mode");
        var apps = Multiline(FocusPageModel.Lines(current?.Apps ?? []), "App ids, one per line (slack.exe)", "flash.settings.focus.category-apps");
        var urls = Multiline(FocusPageModel.Lines(current?.Urls ?? []), "Websites, one per line (example.com)", "flash.settings.focus.category-urls");
        var dimmer = current?.PairDimmer ?? false;
        var ambient = current?.PairAmbient ?? false;
        var timer = current?.PairPomodoro ?? false;

        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(categories.Count == 0 ? Note("No categories.") : list);
        stack.Children.Add(name);
        stack.Children.Add(modes);
        stack.Children.Add(apps);
        stack.Children.Add(urls);
        stack.Children.Add(Buttons(
            Switch(dimmer, "Dimmer", on => dimmer = on, "flash.settings.focus.category-dimmer"), Text("Dimmer"),
            Switch(ambient, "Ambient", on => ambient = on, "flash.settings.focus.category-ambient"), Text("Ambient"),
            Switch(timer, "Timer", on => timer = on, "flash.settings.focus.category-timer"), Text("Timer")));
        stack.Children.Add(Buttons(
            Button("Save", () => _model.SaveCategory(new FocusCategory
            {
                Id = current?.Id ?? "",
                Name = name.Text,
                Mode = CheckedValue(modes, FocusValues.Modes, mode),
                Apps = FocusPageModel.ParseLines(apps.Text),
                Urls = FocusPageModel.ParseLines(urls.Text),
                PairDimmer = dimmer,
                PairAmbient = ambient,
                PairPomodoro = timer,
            }), primary: true, automationId: "flash.settings.focus.category-save"),
            Button("Save as New", () => _model.SaveCategory(new FocusCategory
            {
                Name = name.Text,
                Mode = CheckedValue(modes, FocusValues.Modes, mode),
                Apps = FocusPageModel.ParseLines(apps.Text),
                Urls = FocusPageModel.ParseLines(urls.Text),
                PairDimmer = dimmer,
                PairAmbient = ambient,
                PairPomodoro = timer,
            }), automationId: "flash.settings.focus.category-new"),
            Button("Delete Category", () =>
            {
                if (current is not null)
                {
                    _model.DeleteCategory(current.Id);
                }
            }, automationId: "flash.settings.focus.category-delete")));
        stack.Children.Add(Error(_model.ErrorOf("categories")));
        return Card(stack);
    }

    private UIElement TransferCard()
    {
        var field = Multiline(_transfer, "Paste exported categories here", "flash.settings.focus.transfer");
        field.TextChanged += (_, _) => _transfer = field.Text;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note("Export fills the field with every category as JSON; Import merges by id, Replace swaps them all."));
        stack.Children.Add(field);
        stack.Children.Add(Buttons(
            Button("Export", () =>
            {
                if (_model.ExportCategories() is { } json)
                {
                    _transfer = json;
                    Build();
                }
            }, automationId: "flash.settings.focus.export"),
            Button("Import", () => _model.ImportCategories(_transfer, replace: false), automationId: "flash.settings.focus.import"),
            Button("Replace All", () => _model.ImportCategories(_transfer, replace: true), automationId: "flash.settings.focus.replace")));
        stack.Children.Add(Error(_model.ErrorOf("transfer")));
        return Card(stack);
    }

    private FocusCategory? Selected() =>
        _model.Categories.Count == 0 ? null : _model.Categories[Math.Clamp(_selected, 0, _model.Categories.Count - 1)];

    private static string ModeCaption(FocusCategory category)
    {
        var verb = category.Mode == FocusValues.Allow ? "Allows only" : "Blocks";
        var noun = category.Apps.Count == 1 ? "app" : "apps";
        return $"{verb} {category.Apps.Count} {noun}";
    }

    private static TextBox Multiline(string text, string placeholder, string automationId)
    {
        var box = Field(text, placeholder, automationId);
        box.AcceptsReturn = true;
        box.TextWrapping = TextWrapping.Wrap;
        return box;
    }
}
