using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for Local Voice Notes and Offline On-Device Dictation.
/// </summary>
public sealed partial class VoiceNoteHudWindow : Window
{
    private readonly Action _onToggleDictation;
    private readonly Action _onCopyDraft;
    private readonly Action _onSaveNote;
    private readonly Action _onExportMd;
    private readonly Action _onClearAll;
    private readonly Action<string> _onCopyNote;
    private readonly Action<string> _onDeleteNote;
    private readonly Action _onOpenPrivacy;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the Local Voice Note HUD window.</summary>
    public VoiceNoteHudWindow(
        Action onToggleDictation,
        Action onCopyDraft,
        Action onSaveNote,
        Action onExportMd,
        Action onClearAll,
        Action<string> onCopyNote,
        Action<string> onDeleteNote,
        Action onOpenPrivacy,
        Action onHide)
    {
        _onToggleDictation = onToggleDictation;
        _onCopyDraft = onCopyDraft;
        _onSaveNote = onSaveNote;
        _onExportMd = onExportMd;
        _onClearAll = onClearAll;
        _onCopyNote = onCopyNote;
        _onDeleteNote = onDeleteNote;
        _onOpenPrivacy = onOpenPrivacy;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="VoiceNoteModel"/> state to the HUD.</summary>
    public void Render(VoiceNoteModel model)
    {
        HeaderStatusText.Text = model.FormatSummary();

        var listening = model.State == VoiceNoteState.Listening;
        LiveStateText.Text = listening
            ? "LISTENING - Windows Speech Recognition (online dictation)"
            : "Ready - Windows Speech Recognition (online dictation)";
        DictateButton.Content = listening ? "Stop Dictation" : "Start Dictation";

        var draft = model.CombinedDraftText;
        DraftText.Text = string.IsNullOrWhiteSpace(draft)
            ? "Press Space or click Start Dictation to speak..."
            : draft;
        DraftText.Foreground = string.IsNullOrWhiteSpace(draft)
            ? ResolveBrush("FlashTextSecondaryBrush")
            : ResolveBrush("FlashTextPrimaryBrush");

        var hasDraft = !string.IsNullOrWhiteSpace(draft);
        var hasNotes = model.Notes.Count > 0;
        CopyDraftButton.IsEnabled = hasDraft;
        SaveNoteButton.IsEnabled = hasDraft;
        ExportMdButton.IsEnabled = hasDraft || hasNotes;
        ClearAllButton.IsEnabled = hasNotes;

        if (!string.IsNullOrWhiteSpace(model.StatusMessage))
        {
            BannerText.Text = model.StatusMessage;
            BannerRow.Visibility = Visibility.Visible;
            PrivacySettingsButton.Visibility = model.State == VoiceNoteState.PermissionRequired
                ? Visibility.Visible
                : Visibility.Collapsed;
        }
        else
        {
            BannerText.Text = string.Empty;
            BannerRow.Visibility = Visibility.Collapsed;
            PrivacySettingsButton.Visibility = Visibility.Collapsed;
        }

        NotesPanel.Children.Clear();
        for (var i = 0; i < model.Notes.Count; i++)
        {
            NotesPanel.Children.Add(BuildNoteRow(model.Notes[i]));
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
        appWindow.Resize(new SizeInt32(VoiceNoteMetrics.WindowWidth, VoiceNoteMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - VoiceNoteMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - VoiceNoteMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.S;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        CapsuleGrid.ColumnSpacing = FlashTokens.Space.S;
        LiveCapsule.Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S);
        LiveCapsule.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
        DraftCard.Padding = new Thickness(FlashTokens.Space.M);
        DraftCard.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
        ActionBar.Spacing = FlashTokens.Space.S;
        BannerRow.Spacing = FlashTokens.Space.S;
        NotesPanel.Spacing = FlashTokens.Space.Xs;
    }

    private void WireControls()
    {
        HideButton.Click += (_, _) => _onHide();
        DictateButton.Click += (_, _) => _onToggleDictation();
        CopyDraftButton.Click += (_, _) => _onCopyDraft();
        SaveNoteButton.Click += (_, _) => _onSaveNote();
        ExportMdButton.Click += (_, _) => _onExportMd();
        ClearAllButton.Click += (_, _) => _onClearAll();
        PrivacySettingsButton.Click += (_, _) => _onOpenPrivacy();
        Root.PreviewKeyDown += OnRootPreviewKeyDown;
    }

    private void OnRootPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onHide();
            return;
        }
        if (e.Key == VirtualKey.Space)
        {
            e.Handled = true;
            _onToggleDictation();
        }
    }

    private Border BuildNoteRow(VoiceNoteEntry entry)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var stack = new StackPanel { Orientation = Orientation.Vertical };
        stack.Children.Add(new TextBlock
        {
            Text = entry.Text,
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 2,
            TextWrapping = TextWrapping.Wrap,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });
        stack.Children.Add(new TextBlock
        {
            Text = entry.CreatedAtUtc.ToLocalTime().ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture),
            Foreground = ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(stack, 0);
        row.Children.Add(stack);

        var id = entry.Id;
        var copyBtn = new Button
        {
            Content = "Copy Note",
            VerticalAlignment = VerticalAlignment.Center,
        };
        copyBtn.Click += (_, _) => _onCopyNote(id);
        Grid.SetColumn(copyBtn, 1);
        row.Children.Add(copyBtn);

        var delBtn = new Button
        {
            Content = "Remove",
            VerticalAlignment = VerticalAlignment.Center,
        };
        delBtn.Click += (_, _) => _onDeleteNote(id);
        Grid.SetColumn(delBtn, 2);
        row.Children.Add(delBtn);

        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgCardBrush"),
            Child = row,
        };
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
