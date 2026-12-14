using System.Globalization;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Display;

/// <summary>
/// The quick bar above the rows: the output and input pickers (they set the default device) and the master row
/// (the default output's volume and mute). Built once; a render only refreshes items and values.
/// </summary>
public sealed partial class AudioMixerHudWindow
{
    private Action<string>? _onSetDefaultDevice;
    private Action<int>? _onSetMasterVolume;
    private Action? _onToggleMasterMute;
    private ComboBox? _outputPicker;
    private ComboBox? _inputPicker;
    private Slider? _masterSlider;
    private Button? _masterMute;
    private TextBlock? _masterPct;
    private List<string> _outputIds = [];
    private List<string> _inputIds = [];

    /// <summary>Connects the quick bar: picking a device makes it the default, the master row drives the
    /// default output.</summary>
    public void WireQuickBar(Action<string> onSetDefaultDevice, Action<int> onSetMasterVolume, Action onToggleMasterMute)
    {
        _onSetDefaultDevice = onSetDefaultDevice;
        _onSetMasterVolume = onSetMasterVolume;
        _onToggleMasterMute = onToggleMasterMute;
        if (_outputPicker is not null)
        {
            return;
        }
        QuickPanel.Spacing = FlashTokens.Space.S;
        _outputPicker = Picker("Output", "flash.audio-mixer.output-picker");
        _inputPicker = Picker("Input", "flash.audio-mixer.input-picker");
        _outputPicker.SelectionChanged += (_, _) => PickDefault(_outputPicker, _outputIds);
        _inputPicker.SelectionChanged += (_, _) => PickDefault(_inputPicker, _inputIds);

        var master = new Grid { ColumnSpacing = FlashTokens.Space.S };
        master.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        master.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        master.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        master.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var label = new TextBlock
        {
            Text = "Master",
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        };
        _masterSlider = new Slider { Minimum = 0, Maximum = 100, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAutomationId(_masterSlider, "flash.audio-mixer.master");
        AutomationProperties.SetName(_masterSlider, "Master volume");
        _masterSlider.ValueChanged += (_, args) =>
        {
            if (!_syncing)
            {
                _onSetMasterVolume?.Invoke((int)Math.Round(args.NewValue));
            }
        };
        _masterPct = new TextBlock { VerticalAlignment = VerticalAlignment.Center, Foreground = ResolveBrush("FlashTextSecondaryBrush") };
        _masterMute = new Button { Content = "Mute", VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAutomationId(_masterMute, "flash.audio-mixer.master-mute");
        _masterMute.Click += (_, _) => _onToggleMasterMute?.Invoke();
        Grid.SetColumn(_masterSlider, 1);
        Grid.SetColumn(_masterPct, 2);
        Grid.SetColumn(_masterMute, 3);
        master.Children.Add(label);
        master.Children.Add(_masterSlider);
        master.Children.Add(_masterPct);
        master.Children.Add(_masterMute);

        QuickPanel.Children.Add(PickerRow("Output", _outputPicker));
        QuickPanel.Children.Add(PickerRow("Input", _inputPicker));
        QuickPanel.Children.Add(master);
    }

    private void RenderQuickBar(AudioMixerModel model)
    {
        if (_outputPicker is null || _inputPicker is null || _masterSlider is null || _masterMute is null || _masterPct is null)
        {
            return;
        }
        QuickPanel.Visibility = model.IsAvailable ? Visibility.Visible : Visibility.Collapsed;
        _outputIds = FillPicker(_outputPicker, model.Outputs);
        _inputIds = FillPicker(_inputPicker, model.Inputs);
        if (model.DefaultOutput is { } output)
        {
            _masterSlider.IsEnabled = true;
            _masterMute.IsEnabled = true;
            if (Math.Abs(_masterSlider.Value - output.VolumePercent) >= 0.5)
            {
                _masterSlider.Value = output.VolumePercent;
            }
            _masterMute.Content = output.IsMuted ? "Unmute" : "Mute";
            _masterPct.Text = output.IsMuted ? "Muted" : string.Format(CultureInfo.InvariantCulture, "{0}%", output.VolumePercent);
            _masterPct.Foreground = output.IsMuted ? ResolveBrush("FlashAccentTextBrush") : ResolveBrush("FlashTextSecondaryBrush");
        }
        else
        {
            _masterSlider.IsEnabled = false;
            _masterMute.IsEnabled = false;
            _masterPct.Text = "";
        }
    }

    // Called inside a render (_syncing set), so refilling and reselecting never reads back as the user's pick.
    private static List<string> FillPicker(ComboBox picker, IReadOnlyList<AudioDeviceEndpointInfo> devices)
    {
        var ids = devices.Select(d => d.DeviceId).ToList();
        var names = devices.Select(d => d.DisplayName).ToList();
        var same = picker.Items.Count == names.Count
            && picker.Items.Select(i => i as string).SequenceEqual(names, StringComparer.Ordinal);
        if (!same)
        {
            picker.Items.Clear();
            foreach (var name in names)
            {
                picker.Items.Add(name);
            }
        }
        picker.SelectedIndex = devices.ToList().FindIndex(d => d.IsDefault);
        picker.IsEnabled = devices.Count > 1;
        return ids;
    }

    private void PickDefault(ComboBox picker, List<string> ids)
    {
        if (_syncing || picker.SelectedIndex < 0 || picker.SelectedIndex >= ids.Count)
        {
            return;
        }
        _onSetDefaultDevice?.Invoke(ids[picker.SelectedIndex]);
    }

    private static ComboBox Picker(string name, string automationId)
    {
        var picker = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetAutomationId(picker, automationId);
        AutomationProperties.SetName(picker, name + " device");
        return picker;
    }

    private Grid PickerRow(string label, ComboBox picker)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.Children.Add(new TextBlock
        {
            Text = label,
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(picker, 1);
        row.Children.Add(picker);
        return row;
    }

    // The letter badge in place of an app icon: a session gives a process id, not an icon, and reading icons from
    // other processes' images would cost a file read per row on every refresh.
    private Border Badge(AudioAppSessionInfo app) => new()
    {
        Width = FlashTokens.Icon.Semantic.StripSize,
        Height = FlashTokens.Icon.Semantic.StripSize,
        CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        Background = ResolveBrush("FlashBgWindowBrush"),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock
        {
            Text = app.Badge,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashAccentTextBrush"),
        },
    };
}
