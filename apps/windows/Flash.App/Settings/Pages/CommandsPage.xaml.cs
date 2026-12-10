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
            var recorder = new ShortcutRecorderControl(_recorder, row.Hotkey, "flash.settings.command-shortcut", $"Shortcut for {row.Title}", isClearable: true)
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
            // A hotkey that does not work now is a problem to fix, so it reads red as a refused one does.
            var control = PageModel.HotkeyControl(key);
            under.Children.Add(ShortcutLine(_model.ErrorOf(control) ?? row.HotkeyStatus, _model.WarningOf(control)));
            under.Children.Add(Error(_model.ErrorOf(PageModel.AliasControl(key))));
            var label = Row(row.Title, controls, under);
            if (row.Missing && label.Children[0] is TextBlock title)
            {
                title.Style = Flash.App.Settings.SettingsUi.StyleOf("SettingsGreyed");
            }
            rows.Add(label);
        }
        Body.Children.Add(Card([.. rows]));
    }

    private void EditAliases(CommandRow row) =>
        _ = _host.OpenSheet(AliasSheet.Build(_host, row.Title, row.Aliases,
            alias => _model.AddAlias(row.ItemKey, alias), alias => _ = _model.RemoveAlias(row.ItemKey, alias)));
}
