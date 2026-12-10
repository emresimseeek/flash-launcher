using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Clipboard: the watcher's state, clearing the history and the ignored apps.</summary>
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
        Body.Children.Add(Title("Clipboard"));
        Body.Children.Add(Card(
            Row(_model.State, null),
            Row("Clipboard history", Button("Clear History…", ConfirmClear, automationId: "flash.settings.clear-clipboard"),
                _model.ClearedLine is not null ? Note(_model.ClearedLine) : Error(_model.ErrorOf("clear")))));

        Body.Children.Add(Heading("Ignored apps"));
        var ignored = _model.Ignored;
        var list = List(ignored.Count, i => (_nameOf(ignored[i]) ?? ignored[i], null, false), "flash.settings.ignored-apps");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note(ClipboardPageModel.IgnoredNote));
        stack.Children.Add(ignored.Count == 0 ? Note("No ignored apps.") : list);
        var field = Field("", "App id or program name (app.exe)", "flash.settings.ignored-field");
        stack.Children.Add(Buttons(
            field,
            Button("Add", () =>
            {
                if (field.Text.Trim().Length > 0)
                {
                    _model.AddIgnored(field.Text.Trim());
                }
            }),
            Button("Remove", () => _model.RemoveIgnored(list.SelectedIndex))));
        stack.Children.Add(Error(_model.ErrorOf("ignored")));
        Body.Children.Add(Card(stack));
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
