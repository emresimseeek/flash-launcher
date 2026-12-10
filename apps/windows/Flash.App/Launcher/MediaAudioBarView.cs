using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.NowPlaying;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>What the audio bar's controls ask the app to do.</summary>
/// <param name="ToggleMute">Mute or unmute the output device.</param>
/// <param name="DragVolume">The volume bar was pressed or dragged to this fraction of full.</param>
/// <param name="EndVolumeDrag">The volume bar's drag ended.</param>
/// <param name="OpenSoundSettings">Open the Sound settings, where the user picks the output device.</param>
internal sealed record MediaAudioCommands(Action ToggleMute, Action<double> DragVolume, Action EndVolumeDrag, Action OpenSoundSettings);

/// <summary>
/// The Media Controller's bottom bar, under a rule: the mute button, the volume bar and its percentage, and
/// the output device's name. The default device is shown, not picked: Windows lets only the user assign it, so
/// a link beside the name opens the Sound settings where they do.
/// Like the rest of the surface, nothing here takes focus from the search field.
/// </summary>
internal sealed class MediaAudioBarView
{
    private const string SoundSettings = "Sound settings";

    private readonly Grid _root = new();
    private readonly Button _mute;
    private readonly SymbolIcon _muteGlyph = new(Symbol.Volume);
    private readonly MediaScrubber _volume;
    private readonly TextBlock _percent;
    private readonly TextBlock _device;

    public MediaAudioBarView(MediaAudioCommands commands)
    {
        _mute = MediaPaint.Glyph(Symbol.Volume, FlashTokens.Media.SmallButtonSize, "Mute", commands.ToggleMute);
        _mute.Content = _muteGlyph;
        AutomationProperties.SetAutomationId(_mute, "flash.media.mute");
        _volume = new MediaScrubber(commands.DragVolume, "flash.media.volume", "Volume", commands.EndVolumeDrag);
        _percent = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
        AutomationProperties.SetAutomationId(_percent, "flash.media.volumePercent");
        _device = MediaPaint.Text(MediaPaint.Note, FlashTokens.Font.Size.Keycap);
        _device.HorizontalAlignment = HorizontalAlignment.Right;
        _device.HorizontalTextAlignment = TextAlignment.Right;
        AutomationProperties.SetAutomationId(_device, "flash.media.outputDevice");
        var settings = new Button
        {
            Style = MediaPaint.ButtonFace,
            Content = SoundSettings,
            Height = FlashTokens.Launcher.StorePillHeight,
            Padding = new Thickness(FlashTokens.Launcher.StorePillPadH, 0, FlashTokens.Launcher.StorePillPadH, 0),
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        settings.Click += (_, _) => commands.OpenSoundSettings();
        AutomationProperties.SetName(settings, SoundSettings);
        AutomationProperties.SetAutomationId(settings, "flash.media.soundSettings");

        var row = new Grid { ColumnSpacing = FlashTokens.Media.AudioGap, Height = FlashTokens.Media.AudioBarHeight };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Media.VolumeSliderWidth) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Media.VolumePercentWidth) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star), MinWidth = FlashTokens.Media.DeviceMinWidth });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Place(row, _mute, 0);
        Place(row, _volume.Root, 1);
        Place(row, _percent, 2);
        Place(row, _device, 3);
        Place(row, settings, 4);

        var rule = new Border { Style = SettingsUi.StyleOf("SettingsDivider") };
        _root.Padding = new Thickness(FlashTokens.Media.PadH, 0, FlashTokens.Media.PadH, 0);
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.Children.Add(rule);
        Grid.SetRow(row, 1);
        _root.Children.Add(row);
        AutomationProperties.SetAutomationId(_root, "flash.media.audio");
    }

    /// <summary>The bar, placed under the surface's panes.</summary>
    public FrameworkElement Root => _root;

    /// <summary>Draws <paramref name="bar"/>. A muted output's button takes the accent face, as the Mac
    /// tints its mute button.</summary>
    public void Show(MediaAudioBar bar)
    {
        _muteGlyph.Symbol = bar.IsSilent ? Symbol.Mute : Symbol.Volume;
        _mute.Style = bar.IsMuted ? MediaPaint.PrimaryFace : MediaPaint.ButtonFace;
        var name = bar.IsMuted ? "Unmute" : "Mute";
        AutomationProperties.SetName(_mute, name);
        ToolTipService.SetToolTip(_mute, name);
        _volume.CanSeek = bar.CanSetVolume;
        _volume.ShowFraction(bar.Fraction);
        _volume.IsEnabled = bar.CanSetVolume;
        _percent.Text = bar.Percent;
        AutomationProperties.SetName(_percent, $"Volume {bar.Percent}");
        _device.Text = bar.Device;
        AutomationProperties.SetName(_device, $"Output: {bar.Device}");
        ToolTipService.SetToolTip(_device, bar.Device);
    }

    private static void Place(Grid grid, FrameworkElement child, int column)
    {
        Grid.SetColumn(child, column);
        grid.Children.Add(child);
    }
}
