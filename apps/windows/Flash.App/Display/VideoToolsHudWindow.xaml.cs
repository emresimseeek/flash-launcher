using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using Windows.Graphics;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for Quick Video Compressor, Trimmer, and Audio Extractor.
/// </summary>
public sealed partial class VideoToolsHudWindow : Window
{
    private readonly Action<string> _onInputPicked;
    private readonly Action<VideoToolMode> _onModeChanged;
    private readonly Action<VideoCompressPreset> _onPresetChanged;
    private readonly Action<double, double> _onExportRequested;
    private readonly Action _onCancelRequested;
    private readonly Action _onRevealRequested;
    private readonly Action _onHide;
    private bool _syncing;
    private bool _allowClose;

    /// <summary>Creates the Video Tools HUD window.</summary>
    public VideoToolsHudWindow(
        Action<string> onInputPicked,
        Action<VideoToolMode> onModeChanged,
        Action<VideoCompressPreset> onPresetChanged,
        Action<double, double> onExportRequested,
        Action onCancelRequested,
        Action onRevealRequested,
        Action onHide)
    {
        _onInputPicked = onInputPicked;
        _onModeChanged = onModeChanged;
        _onPresetChanged = onPresetChanged;
        _onExportRequested = onExportRequested;
        _onCancelRequested = onCancelRequested;
        _onRevealRequested = onRevealRequested;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        PopulatePresets();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="VideoToolsModel"/> state to the HUD.</summary>
    public void Render(VideoToolsModel model)
    {
        _syncing = true;
        try
        {
            HeaderStatusText.Text = model.FormatSummary();

            InputLabelText.Text = string.IsNullOrWhiteSpace(model.InputPath)
                ? "No video selected"
                : string.Format(
                    CultureInfo.InvariantCulture,
                    "{0} ({1:F1}s)",
                    Path.GetFileName(model.InputPath),
                    model.DurationSeconds);

            var running = model.State == VideoExportState.Running;
            BrowseButton.IsEnabled = !running;
            CompressModeButton.IsEnabled = !running;
            TrimModeButton.IsEnabled = !running;
            AudioModeButton.IsEnabled = !running;
            PresetPicker.IsEnabled = !running;
            TrimStartBox.IsEnabled = !running;
            TrimEndBox.IsEnabled = !running;

            PresetRow.Visibility = model.Mode == VideoToolMode.ExtractAudio
                ? Visibility.Collapsed
                : Visibility.Visible;
            TrimRow.Visibility = model.Mode == VideoToolMode.Trim
                ? Visibility.Visible
                : Visibility.Collapsed;

            PresetPicker.SelectedIndex = model.Preset switch
            {
                VideoCompressPreset.Fhd1080High => 1,
                VideoCompressPreset.CompactShare => 2,
                _ => 0,
            };

            if (!TrimStartBox.FocusState.Equals(FocusState.Keyboard))
            {
                TrimStartBox.Text = model.TrimStartSeconds.ToString("0.#", CultureInfo.InvariantCulture);
            }
            if (!TrimEndBox.FocusState.Equals(FocusState.Keyboard))
            {
                TrimEndBox.Text = model.TrimEndSeconds.ToString("0.#", CultureInfo.InvariantCulture);
            }

            ExportProgressBar.Value = model.ProgressPercent;
            FeedbackText.Text = model.StatusMessage ?? string.Empty;

            ExportButton.IsEnabled = !running && !string.IsNullOrWhiteSpace(model.InputPath);
            CancelButton.IsEnabled = running;
            RevealButton.IsEnabled = !running && !string.IsNullOrWhiteSpace(model.LastOutputPath);

            UpdateModeVisuals(model.Mode);
        }
        finally
        {
            _syncing = false;
        }
    }

    /// <summary>Closes the window unconditionally during controller disposal.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        Close();
    }

    private void ConfigureWindowChrome()
    {
        var appWindow = AppWindow;
        if (appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        }

        appWindow.IsShownInSwitchers = false;
        appWindow.Resize(new SizeInt32(VideoToolsMetrics.WindowWidth, VideoToolsMetrics.WindowHeight));
        PositionBottomRight(appWindow);

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onHide();
            }
        };
    }

    private static void PositionBottomRight(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var margin = (int)FlashTokens.Space.L;
        var x = work.X + Math.Max(0, work.Width - VideoToolsMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - VideoToolsMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        InputRow.ColumnSpacing = FlashTokens.Space.S;
        ModeBar.Spacing = FlashTokens.Space.S;
        PresetRow.ColumnSpacing = FlashTokens.Space.S;
        TrimRow.ColumnSpacing = FlashTokens.Space.S;
        ProgressPanel.Spacing = FlashTokens.Space.Xs;
        ActionBar.Spacing = FlashTokens.Space.S;
    }

    private void PopulatePresets()
    {
        PresetPicker.Items.Add("720p Medium (Balanced)");
        PresetPicker.Items.Add("1080p High Quality");
        PresetPicker.Items.Add("Compact Share (480p)");
        PresetPicker.SelectedIndex = 0;
    }

    private void WireControls()
    {
        HideButton.Click += (_, _) => _onHide();
        BrowseButton.Click += async (_, _) => await PickVideoFileAsync();
        CompressModeButton.Click += (_, _) => _onModeChanged(VideoToolMode.Compress);
        TrimModeButton.Click += (_, _) => _onModeChanged(VideoToolMode.Trim);
        AudioModeButton.Click += (_, _) => _onModeChanged(VideoToolMode.ExtractAudio);
        PresetPicker.SelectionChanged += (_, _) =>
        {
            if (_syncing)
            {
                return;
            }
            var preset = PresetPicker.SelectedIndex switch
            {
                1 => VideoCompressPreset.Fhd1080High,
                2 => VideoCompressPreset.CompactShare,
                _ => VideoCompressPreset.Hd720Medium,
            };
            _onPresetChanged(preset);
        };
        ExportButton.Click += (_, _) =>
        {
            var start = TryParseSeconds(TrimStartBox.Text);
            var end = TryParseSeconds(TrimEndBox.Text);
            _onExportRequested(start, end);
        };
        CancelButton.Click += (_, _) => _onCancelRequested();
        RevealButton.Click += (_, _) => _onRevealRequested();
    }

    private async Task PickVideoFileAsync()
    {
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            for (var i = 0; i < VideoToolsModel.AllowedExtensions.Count; i++)
            {
                picker.FileTypeFilter.Add(VideoToolsModel.AllowedExtensions[i]);
            }
            var result = await picker.PickSingleFileAsync();
            if (result is not null && !string.IsNullOrWhiteSpace(result.Path))
            {
                _onInputPicked(result.Path);
            }
        }
        catch
        {
            // Ignore picker cancellation or unavailable shell errors.
        }
    }

    private void UpdateModeVisuals(VideoToolMode mode)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        CompressModeButton.Foreground = mode == VideoToolMode.Compress ? accent : secondary;
        TrimModeButton.Foreground = mode == VideoToolMode.Trim ? accent : secondary;
        AudioModeButton.Foreground = mode == VideoToolMode.ExtractAudio ? accent : secondary;
    }

    private static double TryParseSeconds(string? text) =>
        double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var val) ? val : 0;

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
