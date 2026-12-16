using Flash.Kit.NowPlaying;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings -> Plugins: the installed list with its search on the left and the selected plugin on the right
/// (its summary and actions, permissions, sign-in, settings, shortcuts and help), each column scrolling on
/// its own. The page is built once; a keystroke in the search refilters the list in place, and a model
/// change rebuilds only the detail column and rebinds the rows on screen.
/// </summary>
internal sealed partial class PluginsPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly PluginsPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private readonly Func<Task<string?>> _pickFolder;
    private readonly MediaPreferences? _media;
    private readonly Action? _openStore;
    private readonly StackPanel _banner = new() { Spacing = SettingsLayout.SectionGap };
    private Grid? _panes;
    private ScrollViewer? _emptyView;
    private TextBlock? _reviewError;
    private ToggleButton? _traySwitch;
    private ToggleButton? _lyricsSwitch;
    private ToggleButton? _emptyTraySwitch;
    private ToggleButton? _emptyLyricsSwitch;
    private bool _isReviewShown;
    private bool _isWaitingForSheet;

    public PluginsPage(
        SettingsPageHost host,
        PluginsPageModel model,
        ShortcutRecorder recorder,
        Func<Task<string?>> pickFolder,
        MediaPreferences? media,
        Action? openStore = null)
    {
        _host = host;
        _model = model;
        _recorder = recorder;
        _pickFolder = pickFolder;
        _media = media;
        _openStore = openStore;
        InitializeComponent();
        BuildSkeleton();
        KeyDown += OnKeyDown;
        // The model and the media switches outlive this view (the window keeps the model while it is open),
        // so the view listens only while it is shown: a view left behind must not open sheets over another
        // page or stop a recording there.
        Loaded += (_, _) => OnShown();
        Unloaded += (_, _) => OnHidden();
    }

    /// <summary>Selects a specific plugin when Settings opens at a plugin target.</summary>
    public bool FocusTarget(string? detail)
    {
        if (!string.IsNullOrWhiteSpace(detail))
        {
            _model.SelectPlugin(detail);
            return true;
        }
        return false;
    }

    private void OnShown()
    {
        _model.Changed += OnModelChanged;
        if (_media is { } media)
        {
            media.Changed += ShowMediaSwitches;
            ShowMediaSwitches();
        }
        // Changes made while the view was away (a reload, a selection asked for by FocusTarget) show now.
        Refresh();
    }

    private void OnHidden()
    {
        _model.Changed -= OnModelChanged;
        if (_media is { } media)
        {
            media.Changed -= ShowMediaSwitches;
        }
        StopWaitingForSheet();
    }

    private void OnModelChanged() => DispatcherQueue.TryEnqueue(Refresh);

    private void CancelRecording()
    {
        foreach (var r in _recorders)
        {
            r.Cancel();
        }
    }

    private void BuildSkeleton()
    {
        Body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Body.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        _banner.Margin = new Thickness(0, 0, 0, SettingsLayout.HeadingGap);
        Grid.SetRow(_banner, 1);
        Body.Children.Add(_banner);

        var panes = new Grid { ColumnSpacing = SettingsLayout.PaneGap };
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(SettingsLayout.PluginsListWidth) });
        panes.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var rail = BuildRail();
        panes.Children.Add(rail);
        var detail = BuildDetailPane();
        Grid.SetColumn(detail, 1);
        panes.Children.Add(detail);
        Grid.SetRow(panes, 2);
        _panes = panes;
        Body.Children.Add(panes);

        _emptyView = BuildEmptyOverview();
        Grid.SetRow(_emptyView, 2);
        Body.Children.Add(_emptyView);
    }

    private ScrollViewer BuildEmptyOverview()
    {
        var stack = new StackPanel
        {
            MaxWidth = SettingsLayout.ContentMaxWidth,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Spacing = SettingsLayout.HeadingGap,
        };
        var badge = Look.IconBadge.Create(
            Flash.Design.FlashTokens.Settings.HeroBadgeSize,
            Flash.Design.FlashTokens.Radius.BadgeLarge,
            Flash.Design.FlashTokens.Settings.HeroBadgeGlyph);
        Look.IconBadge.Paint(badge, Flash.Kit.Icons.BadgeTone.Magenta, Symbol.Shop);
        badge.HorizontalAlignment = HorizontalAlignment.Center;

        var title = SettingsUi.Text("No Plugins Installed", "SettingsHeading");
        title.HorizontalAlignment = HorizontalAlignment.Center;
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);

        var note = SettingsUi.Note("Extend Flash with community plugins for GitHub, Linear, Jira, Notion, and more.");
        note.HorizontalAlignment = HorizontalAlignment.Center;
        note.TextAlignment = TextAlignment.Center;

        var hero = new StackPanel
        {
            Spacing = SettingsLayout.ColumnGap,
            Padding = new Thickness(SettingsLayout.PageInset),
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        hero.Children.Add(badge);
        hero.Children.Add(title);
        hero.Children.Add(note);
        if (_openStore is { } openStore)
        {
            var cta = SettingsUi.Button("Browse Plugin Store \u2192", openStore, primary: true, automationId: "flash.plugins.browseStore");
            cta.HorizontalAlignment = HorizontalAlignment.Center;
            cta.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
            hero.Children.Add(cta);
        }
        stack.Children.Add(SettingsUi.Card(hero));

        if (_media is { } media)
        {
            stack.Children.Add(SettingsUi.Heading("Built-in Extensions"));
            _emptyTraySwitch = SettingsUi.Switch(media.IsTrayEnabled, "Tray Player", on => media.IsTrayEnabled = on, "flash.plugins.empty.mediaTray");
            _emptyLyricsSwitch = SettingsUi.Switch(media.ShowsLyrics, "Synced Lyrics", on => media.ShowsLyrics = on, "flash.plugins.empty.mediaLyrics");
            stack.Children.Add(SettingsUi.Card(
                SettingsUi.Row("Media Controller · Tray Player", _emptyTraySwitch,
                    SettingsUi.Note("Show playback controls and now-playing info in the system tray.")),
                SettingsUi.Row("Media Controller · Synced Lyrics", _emptyLyricsSwitch,
                    SettingsUi.Note("Display live synced lyrics while music is playing."))));
        }

        return new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = stack,
            Visibility = Visibility.Collapsed,
        };
    }

    // One path for every change, so the list, the detail and the sheets never disagree about the model.
    private void Refresh()
    {
        if (_model.Disposed)
        {
            return;
        }
        _banner.Children.Clear();
        if (_model.StatusLine is { Length: > 0 } status)
        {
            _banner.Children.Add(SettingsUi.Note(status));
        }
        if (_model.ErrorLine is { Length: > 0 } error)
        {
            _banner.Children.Add(SettingsUi.Error(error, "flash.plugins.error"));
        }
        _banner.Visibility = _banner.Children.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        var showEmptyOverview = _model.List.Rows.Count == 0 && !_model.IsDeveloperMode;
        if (_panes is not null)
        {
            _panes.Visibility = showEmptyOverview ? Visibility.Collapsed : Visibility.Visible;
        }
        if (_emptyView is not null)
        {
            _emptyView.Visibility = showEmptyOverview ? Visibility.Visible : Visibility.Collapsed;
        }
        RefreshRail();
        RebuildDetail();
        RefreshGitSheet();
        ShowReviewWhenAsked();
    }

    // Ctrl+F reaches the search from anywhere on the page, as in a list of anything else.
    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var isCtrlDown = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        if (isCtrlDown && e.Key == VirtualKey.F)
        {
            e.Handled = true;
            _ = _search.Focus(FocusState.Keyboard);
            _search.SelectAll();
        }
    }

    // The switches act on a click only, so setting them here raises no change of their own.
    private void ShowMediaSwitches()
    {
        if (_media is not { } media)
        {
            return;
        }
        if (_traySwitch is { } tray)
        {
            tray.IsChecked = media.IsTrayEnabled;
        }
        if (_lyricsSwitch is { } lyrics)
        {
            lyrics.IsChecked = media.ShowsLyrics;
        }
        if (_emptyTraySwitch is { } emptyTray)
        {
            emptyTray.IsChecked = media.IsTrayEnabled;
        }
        if (_emptyLyricsSwitch is { } emptyLyrics)
        {
            emptyLyrics.IsChecked = media.ShowsLyrics;
        }
    }

    private async void OnInstallFolderClicked()
    {
        var folder = await _pickFolder();
        if (!string.IsNullOrWhiteSpace(folder))
        {
            _ = _model.ReviewFolder(folder);
        }
    }

    // A review the model opened (a folder, an update or a git fetch) shows as a sheet over the page, as on
    // the Mac; closing the sheet any way but Approve cancels the review, so it never reopens by itself. While
    // another sheet holds the window, the review waits for that one to close.
    private void ShowReviewWhenAsked()
    {
        if (!_model.IsReviewOpen)
        {
            StopWaitingForSheet();
            return;
        }
        if (_isReviewShown)
        {
            if (_reviewError is { } line)
            {
                line.Text = _model.ErrorLine ?? "";
                line.Visibility = _model.ErrorLine is null ? Visibility.Collapsed : Visibility.Visible;
            }
            return;
        }
        var sheet = BuildReviewSheet();
        sheet.Unloaded += (_, _) =>
        {
            _isReviewShown = false;
            if (_model.IsReviewOpen)
            {
                _model.CancelReview();
            }
        };
        _isReviewShown = _host.OpenSheet(sheet);
        if (_isReviewShown)
        {
            StopWaitingForSheet();
        }
        else if (!_isWaitingForSheet)
        {
            _isWaitingForSheet = true;
            _host.Sheets.Closed += OnOtherSheetClosed;
        }
    }

    private void OnOtherSheetClosed()
    {
        StopWaitingForSheet();
        _ = DispatcherQueue.TryEnqueue(ShowReviewWhenAsked);
    }

    private void StopWaitingForSheet()
    {
        if (_isWaitingForSheet)
        {
            _isWaitingForSheet = false;
            _host.Sheets.Closed -= OnOtherSheetClosed;
        }
    }

    private StackPanel BuildReviewSheet()
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        var heading = SettingsUi.Text("Review Permissions", "SettingsHeading");
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        sheet.Children.Add(heading);
        foreach (var item in _model.ReviewItems)
        {
            if (item.Part is Flash.Core.ReviewPart.Hash or Flash.Core.ReviewPart.Confirm)
            {
                continue;
            }
            var part = new StackPanel();
            part.Children.Add(SettingsUi.Text(item.Label.Length > 0 ? item.Label : item.Part.ToString(), "SettingsBodyMedium"));
            part.Children.Add(item.IsWarning ? SettingsUi.Error(item.Text) : SettingsUi.Note(item.Text));
            sheet.Children.Add(part);
        }
        // A refused approval keeps the sheet and says why in it, since the page behind is out of reach.
        _reviewError = SettingsUi.Error(null, "flash.plugins.review.error");
        sheet.Children.Add(_reviewError);
        sheet.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button(_model.ReviewConfirmLabel, () =>
            {
                if (_model.ApproveReviewed())
                {
                    _host.CloseSheet();
                }
            }, primary: true, automationId: "flash.plugins.review.approve"),
            SettingsUi.Button("Cancel", _host.CloseSheet, automationId: "flash.plugins.review.cancel")));
        return sheet;
    }
}
