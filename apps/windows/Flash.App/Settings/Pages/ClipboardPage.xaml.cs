using System.Globalization;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Clipboard: the watcher's state, clearing the history, how long clips are kept, encryption at rest,
/// the per-app auto-tags and the ignored apps.</summary>
internal sealed partial class ClipboardPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly ClipboardPageModel _model;
    private readonly Func<string, string?> _nameOf;

    public ClipboardPage(SettingsPageHost host, ClipboardPageModel model, Func<string, string?> nameOf)
    {
        _host = host;
        _model = model;
        _nameOf = nameOf;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        Body.Children.Clear();
        var historyUnder = _model.ClearedLine is not null
            ? Note(_model.ClearedLine)
            : _model.ErrorOf("clear") is { } clearError
                ? Error(clearError)
                : Note(_model.State);
        Body.Children.Add(Card(
            Row("Clipboard history", Button("Clear History…", ConfirmClear, automationId: "flash.settings.clear-clipboard"), historyUnder),
            RetentionRow(),
            Row("Encrypt clipboard history at rest",
                Switch(_model.EncryptAtRest, "Encrypt clipboard history at rest", _model.SetEncryptAtRest, "flash.settings.clipboard-encrypt"),
                _model.ErrorOf("encrypt") is { } encryptError ? Error(encryptError) : Note(ClipboardPageModel.EncryptNote))));

        Body.Children.Add(Heading("Per-App Auto-Tags"));
        Body.Children.Add(Card(AppTagsSection()));

        Body.Children.Add(Heading("Ignored apps"));
        var ignored = _model.Ignored;
        var list = List(ignored.Count, i => (_nameOf(ignored[i]) ?? ignored[i], null, false), "flash.settings.ignored-apps");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note(ClipboardPageModel.IgnoredNote));
        stack.Children.Add(ignored.Count == 0 ? Note(ClipboardPageModel.EmptyIgnoredNote) : list);
        var field = Field("", ClipboardPageModel.IgnoredPlaceholder, "flash.settings.ignored-field");
        var remove = Button("Remove", () => _model.RemoveIgnored(list.SelectedIndex));
        remove.IsEnabled = ignored.Count > 0;
        stack.Children.Add(FieldWithActions(
            field,
            Button("Add", () =>
            {
                if (field.Text.Trim().Length > 0)
                {
                    _model.AddIgnored(field.Text.Trim());
                }
            }),
            remove));
        stack.Children.Add(Error(_model.ErrorOf("ignored")));
        Body.Children.Add(Card(stack));
    }

    // A value written by hand outside the list still shows as picked, as the Auto-Quit minutes do.
    private Grid RetentionRow()
    {
        var days = ClipboardPageModel.RetentionChoices.Select(c => c.Days).ToList();
        if (!days.Contains(_model.RetentionDays))
        {
            days.Add(_model.RetentionDays);
        }
        var options = days.Select(d => (d.ToString(CultureInfo.InvariantCulture), ClipboardPageModel.RetentionLabel(d))).ToList();
        return Row("Keep history for", Choices("retention", options, _model.RetentionDays.ToString(CultureInfo.InvariantCulture),
            v => _model.SetRetentionDays(int.Parse(v, CultureInfo.InvariantCulture)), automationId: "flash.settings.clipboard-retention"),
            _model.ErrorOf("retention") is { } error ? Error(error) : Note("Pinned items are always kept."));
    }

    private StackPanel AppTagsSection()
    {
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note(ClipboardPageModel.AppTagsNote));
        foreach (var rule in _model.AppTagRules)
        {
            var title = _nameOf(rule.AppId) ?? rule.AppId;
            stack.Children.Add(InlineRow(title, Buttons(Text(rule.Value), Button("Remove", () => _model.RemoveAppTagRule(rule.AppId)))));
        }
        var app = Field("", "App id (code.exe or an app's AUMID)", "flash.settings.clipboard-tag-app");
        var tags = Field("", "Tags, separated by commas", "flash.settings.clipboard-tag-tags");
        stack.Children.Add(FieldsWithActions(
            app, new GridLength(1, GridUnitType.Star),
            tags, new GridLength(1, GridUnitType.Star),
            Button("Add", () => _ = _model.SetAppTagRule(app.Text, tags.Text), automationId: "flash.settings.clipboard-tag-add")));
        stack.Children.Add(Error(_model.ErrorOf("appTags")));
        return stack;
    }

    private void ConfirmClear()
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(ClipboardPageModel.ClearQuestion));
        sheet.Children.Add(Buttons(
            Button("Clear", () =>
            {
                _host.CloseSheet();
                _model.Clear();
                if (_model.ClearedLine is { } line)
                {
                    _host.Announce(line);
                }
            }, primary: true),
            Button("Cancel", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }
}
