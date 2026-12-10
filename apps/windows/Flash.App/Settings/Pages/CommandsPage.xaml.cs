using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Commands: every built-in command, then every other item with an alias or a hotkey.</summary>
internal sealed partial class CommandsPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly CommandsPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private readonly List<ShortcutRecorderControl> _recorders = [];

    public CommandsPage(SettingsPageHost host, CommandsPageModel model, ShortcutRecorder recorder)
    {
        _host = host;
        _model = model;
        _recorder = recorder;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    /// <summary>Cancels a recording in progress.</summary>
    public void CancelRecording()
    {
        foreach (var r in _recorders)
        {
            r.Cancel();
        }
    }

    private void Build()
    {
        Body.Children.Clear();
        _recorders.Clear();

        Body.Children.Add(Title("Commands"));
        Body.Children.Add(Note(_model.DanglingLine));
        if (_model.Rows.Count == 0)
        {
            Body.Children.Add(Note("No commands to show."));
            return;
        }
        var rows = new List<UIElement>();
        var focus = _model.TakeFocus();
        foreach (var row in _model.Rows)
        {
            var key = row.ItemKey;
            var recorder = new ShortcutRecorderControl(_recorder, row.Hotkey, "flash.settings.command-shortcut", $"Shortcut for {row.Title}")
            {
                Taken = combo => _model.SetHotkey(key, combo),
                Cleared = () => _model.RemoveHotkey(key),
            };
            _recorders.Add(recorder);
            if (focus is not null && focus.ItemKey == key)
            {
                // After this build is on screen: the recorder needs the focus and a sheet the page under it.
                var item = row;
                _ = DispatcherQueue.TryEnqueue(() =>
                {
                    if (focus.Focus == SettingsFocus.Hotkey)
                    {
                        recorder.Begin();
                    }
                    else
                    {
                        EditAliases(item);
                    }
                });
            }
            var aliases = row.Aliases.Count == 0 ? "No aliases" : string.Join(", ", row.Aliases);
            var controls = Buttons(Button("Edit…", () => EditAliases(row)), recorder);
            var under = new StackPanel();
            under.Children.Add(Note(aliases));
            under.Children.Add(Note(row.HotkeyStatus));
            under.Children.Add(Error(_model.ErrorOf(key + ".hotkey") ?? _model.ErrorOf(key + ".alias")));
            var label = Row(row.Title, controls, under);
            if (row.Missing && label.Children[0] is TextBlock title)
            {
                title.Style = Flash.App.Settings.SettingsUi.StyleOf("SettingsGreyed");
            }
            rows.Add(label);
        }
        Body.Children.Add(Card([.. rows]));
    }

    private void EditAliases(CommandRow row)
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text($"Aliases for {row.Title}", "SettingsHeading"));
        foreach (var alias in row.Aliases)
        {
            sheet.Children.Add(Row(alias, Button("Remove", () =>
            {
                _host.CloseSheet();
                _ = _model.RemoveAlias(row.ItemKey, alias);
            })));
        }
        var field = Field("", "New alias", "flash.settings.alias-field");
        sheet.Children.Add(field);
        sheet.Children.Add(Buttons(
            Button("Add", () =>
            {
                if (_model.AddAlias(row.ItemKey, field.Text))
                {
                    _host.CloseSheet();
                }
            }, primary: true),
            Button("Done", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }
}
