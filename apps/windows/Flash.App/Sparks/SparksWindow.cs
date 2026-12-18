using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Sparks;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Storage.Pickers;
using Windows.System;
using WinRT.Interop;

namespace Flash.App.Sparks;

/// <summary>Sidebar navigation tabs inside the standalone Windows Flash Sparks desktop window.</summary>
internal enum SparksTab
{
    Threads,
    Mcp,
    Automations,
    Skills,
}

/// <summary>
/// Standalone Windows WinUI 3 desktop workspace for **Flash Sparks**.
/// Appears as a normal resizable taskbar window, NEVER closes on Escape or focus loss, and keeps
/// active runs uninterrupted in Rust core when hidden. All sizes, spacing, radii, and brushes come
/// strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal sealed partial class SparksWindow : Window
{
    private readonly SparksController _sparks;
    private readonly Grid _root = new();
    private readonly Border _drag = new();

    private readonly StackPanel _navBar = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly Button _projectPickerButton;
    private readonly TextBlock _projectPickerLabel;
    private readonly Button _envPickerButton;
    private readonly TextBlock _envPickerLabel;
    private readonly Button _machinesButton;
    private readonly TextBox _searchBox;
    private readonly StackPanel _threadList = new() { Spacing = FlashTokens.Space.Xs };
    private readonly TextBlock _footerStatus;

    private readonly StackPanel _toolbar = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
    private readonly Border _centerHost = new();
    private readonly StackPanel _timeline = new() { Spacing = FlashTokens.Space.M };
    private readonly ScrollViewer _timelineScroll;
    private readonly TextBox _composer;
    private readonly Button _sendButton;
    private readonly TextBlock _errorBanner;
    private readonly Border _inspectorHost = new();
    private readonly StackPanel _inspectorList = new() { Spacing = FlashTokens.Space.S };
    private readonly TextBox _diffViewer;
    private readonly TextBox _commitBox;

    private SparksTab _tab = SparksTab.Threads;
    private bool _inspectorVisible = true;
    private bool _inspectorShowSubagents;
    private string _selectedEnvId = "local";
    private string? _selectedProjectId;
    private string? _selectedThreadId;
    private SparksThreadDetail? _detail;
    private IReadOnlyList<SparksChildThread> _children = [];
    private SparksDiffSummary? _diffSummary;
    private string? _selectedDiffPath;
    private SparksDiffFilePatch? _selectedDiffPatch;
    private SparksProjectMcpStatus? _projectMcp;
    private IReadOnlyList<SparksSkillSummary> _skills = [];
    private readonly Dictionary<string, SparksEnvCapabilities> _remoteCaps = new(StringComparer.Ordinal);
    private readonly Dictionary<string, IReadOnlyList<SparksRemoteProjectSummary>> _remoteProjects = new(StringComparer.Ordinal);
    private readonly HashSet<string> _loadingMetadata = new(StringComparer.Ordinal);
    private readonly HashSet<string> _metadataAttempted = new(StringComparer.Ordinal);
    private readonly HashSet<string> _syncingEnvs = new(StringComparer.Ordinal);
    private readonly HashSet<string> _collapsedEnvs = new(StringComparer.Ordinal);
    private readonly Dictionary<string, bool> _lastEnvOnline = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> _secretDrafts = new(StringComparer.Ordinal);
    private readonly Dictionary<string, PasswordBox> _mountedSecretBoxes = new(StringComparer.Ordinal);
    private readonly HashSet<string> _renderedSecretKeys = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> _lastRunStatuses = new(StringComparer.Ordinal);
    private int _remoteBusyCount;
    private long _diffGeneration;
    private long _detailGeneration;
    private bool _dialogOpen;
    private bool _isClosing;

    public SparksWindow(SparksController sparks, string? appearance)
    {
        _sparks = sparks;
        Title = "Flash Sparks";
        _timelineScroll = new ScrollViewer
        {
            Padding = new Thickness(FlashTokens.Space.L),
            Content = _timeline,
        };

        _projectPickerLabel = NotesLook.Line("Select Workspace", "SettingsBodyMedium", FlashTokens.Font.Size.Body);
        _projectPickerButton = BuildSelectorButton("flash.sparks.project", Symbol.Folder, _projectPickerLabel);
        _projectPickerButton.Click += (_, _) => ShowProjectMenu();

        _envPickerLabel = NotesLook.Line("This PC", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        _envPickerButton = BuildSelectorButton("flash.sparks.env", Symbol.Globe, _envPickerLabel);
        _envPickerButton.Click += (_, _) => ShowEnvironmentMenu();

        _machinesButton = NotesLook.Pill("flash.sparks.machines", "Remote Machines & Pairing", () => _ = OpenMachinesDialogAsync());
        _machinesButton.Content = NotesLook.Face(Symbol.Globe, "Machines", "FlashTextSecondaryBrush");

        _searchBox = new TextBox
        {
            PlaceholderText = "Search across machines\u2026",
            Background = NotesLook.Brush("FlashFillFieldBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeControlBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        };
        AutomationProperties.SetAutomationId(_searchBox, "flash.sparks.search");
        _searchBox.TextChanged += (_, _) => RenderThreadList();

        _footerStatus = NotesLook.Line("Idle", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");

        _errorBanner = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
        _errorBanner.TextWrapping = TextWrapping.Wrap;
        _errorBanner.Visibility = Visibility.Collapsed;

        _composer = new TextBox
        {
            PlaceholderText = "Ask Flash Sparks\u2026 (Ctrl+Enter to send)",
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = FlashTokens.Agents.ComposerMinHeight,
            MaxHeight = FlashTokens.Agents.ComposerMaxHeight,
            Background = NotesLook.Brush("FlashFillFieldBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeControlBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        };
        AutomationProperties.SetAutomationId(_composer, "flash.sparks.composer");
        _composer.PreviewKeyDown += OnComposerKeyDown;

        _sendButton = NotesLook.Pill("flash.sparks.send", "Send Prompt", () => _ = SendOrCancelAsync());
        _sendButton.Content = NotesLook.Face(Symbol.Up, "Send", "FlashAccentTextBrush");

        _diffViewer = new TextBox
        {
            IsReadOnly = true,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.NoWrap,
            FontFamily = NotesLook.Mono,
            FontSize = FlashTokens.Font.Size.SectionHeader,
            Background = NotesLook.Brush("FlashFillCodeBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
        };

        _commitBox = new TextBox
        {
            PlaceholderText = "Commit message\u2026",
            Background = NotesLook.Brush("FlashFillFieldBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeControlBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        };

        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Agents.WindowWidth,
            FlashTokens.Agents.WindowHeight,
            IsResizable: true,
            FlashTokens.Agents.WindowMinWidth,
            FlashTokens.Agents.WindowMinHeight));
        AppWindow.Closing += OnClosing;
        _sparks.StateChanged += OnStateChanged;
    }

    public bool IsShown => AppWindow.IsVisible;

    public void ApplyAppearance(string? appearance) => WindowGlue.ApplyAppearance(_root, appearance);

    public void ShowSparks(SparksTab? tab = null, string? threadId = null, bool createNewThread = false)
    {
        _sparks.EnsureLoaded();
        if (tab is { } t)
        {
            _tab = t;
        }
        if (threadId is { Length: > 0 })
        {
            SelectThread(threadId);
        }
        else
        {
            ReloadAll();
        }
        if (createNewThread)
        {
            _ = CreateNewThreadAsync();
        }
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
    }

    public void ForceClose()
    {
        _isClosing = true;
        _sparks.StateChanged -= OnStateChanged;
        ClearSecretControls();
        Close();
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isClosing)
        {
            return;
        }
        // Keep active runs alive in Rust core; hide the window cleanly without losing background work.
        ClearSecretControls();
        args.Cancel = true;
        AppWindow.Hide();
    }

    private void ClearSecretControls()
    {
        foreach (var box in _mountedSecretBoxes.Values)
        {
            box.Password = string.Empty;
        }
        _mountedSecretBoxes.Clear();
        _renderedSecretKeys.Clear();
        _secretDrafts.Clear();
    }

    private void OnStateChanged(SparksState state)
    {
        if (_isClosing)
        {
            return;
        }
        _ = DispatcherQueue.TryEnqueue(() =>
        {
            if (_isClosing)
            {
                return;
            }
            SyncEnvironmentTracking(state);
            if (_selectedEnvId != "local" && _sparks.EnvironmentOf(_selectedEnvId)?.IsOutboundReachable != true)
            {
                _selectedEnvId = "local";
            }
            if (_selectedThreadId is { } sel && !state.Inbox.Any(t => t.Id == sel))
            {
                SelectThread(null);
                return;
            }
            if (!IsShown)
            {
                return;
            }
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
        });
    }

    private void SyncEnvironmentTracking(SparksState state)
    {
        var liveIds = new HashSet<string>(StringComparer.Ordinal);
        foreach (var env in state.Environments)
        {
            _ = liveIds.Add(env.Id);
            if (_lastEnvOnline.TryGetValue(env.Id, out var wasOnline) && !wasOnline && env.IsOnline)
            {
                _ = _metadataAttempted.Remove(env.Id);
            }
            _lastEnvOnline[env.Id] = env.IsOnline;
        }
        foreach (var stale in _lastEnvOnline.Keys.Where(id => !liveIds.Contains(id)).ToList())
        {
            _ = _lastEnvOnline.Remove(stale);
            _ = _metadataAttempted.Remove(stale);
            _ = _syncingEnvs.Remove(stale);
            _ = _collapsedEnvs.Remove(stale);
            _ = _remoteCaps.Remove(stale);
            _ = _remoteProjects.Remove(stale);
        }
    }

    private SparksThread? ActiveThread =>
        _detail?.Thread ?? _sparks.State.Inbox.FirstOrDefault(t => t.Id == _selectedThreadId);

    private SparksProject? ActiveProject
    {
        get
        {
            if (_selectedProjectId is { } selPid
                && _sparks.LocalProjects.FirstOrDefault(p => p.Id == selPid) is { } selProj)
            {
                return selProj;
            }
            if (ActiveThread?.ProjectId is { } thrPid
                && _sparks.LocalProjects.FirstOrDefault(p => p.Id == thrPid) is { } thrProj)
            {
                return thrProj;
            }
            return _sparks.LocalProjects.FirstOrDefault();
        }
    }

    private bool IsRemoteBusy => _remoteBusyCount > 0;

    private void BeginBusy() => _remoteBusyCount++;

    private void EndBusy() => _remoteBusyCount = Math.Max(0, _remoteBusyCount - 1);

    private void ReloadAll()
    {
        _sparks.Refresh();
        SyncEnvironmentTracking(_sparks.State);
        if (_selectedThreadId is null)
        {
            _selectedThreadId = _selectedProjectId is { } pid
                ? _sparks.State.Inbox.FirstOrDefault(t => t.ProjectId == pid)?.Id
                : _sparks.State.Inbox.FirstOrDefault()?.Id;
        }
        if (_sparks.OutboundEnvironments.Count == 0)
        {
            _selectedProjectId ??= ActiveThread?.ProjectId ?? _sparks.LocalProjects.FirstOrDefault()?.Id;
        }
        ReloadSelectedThread(syncRemote: true);
        ReloadProjectAux();
        foreach (var env in _sparks.OutboundEnvironments)
        {
            if (!_metadataAttempted.Contains(env.Id))
            {
                _ = LoadRemoteMetadataAsync(env.Id);
            }
        }
        RenderAll();
    }

    private void SelectThread(string? threadId)
    {
        var prevEffectiveProject = ActiveProject?.Id;
        ++_diffGeneration;
        ++_detailGeneration;
        _selectedThreadId = threadId;
        _diffSummary = null;
        _selectedDiffPath = null;
        _selectedDiffPatch = null;
        ClearSecretControls();
        _lastRunStatuses.Clear();
        if (threadId is not null && _sparks.State.Inbox.FirstOrDefault(t => t.Id == threadId) is { } thr)
        {
            if (!thr.IsRemote && (_selectedProjectId is not null || _sparks.OutboundEnvironments.Count == 0))
            {
                _selectedProjectId = thr.ProjectId;
            }
            if (thr.Unread)
            {
                _ = _sparks.UpdateThread(threadId, unread: false);
            }
        }
        ReloadSelectedThread(syncRemote: true);
        var currentEffectiveProject = ActiveProject?.Id;
        if (currentEffectiveProject != prevEffectiveProject
            || _projectMcp?.ProjectId != currentEffectiveProject)
        {
            ReloadProjectAux();
        }
        RenderAll();
    }

    private void ReloadSelectedThread(bool? includeDiff = null, bool syncRemote = false)
    {
        if (_selectedThreadId is not { } tid)
        {
            _detail = null;
            _children = [];
            _diffSummary = null;
            _selectedDiffPath = null;
            _selectedDiffPatch = null;
            _lastRunStatuses.Clear();
            return;
        }
        var isRemote = _sparks.State.Inbox.FirstOrDefault(t => t.Id == tid)?.IsRemote
            ?? _detail?.Thread.IsRemote
            ?? false;
        var wantsDiff = includeDiff ?? (_inspectorVisible && !_inspectorShowSubagents);
        var syncDiff = wantsDiff && !isRemote;
        var freshLocal = _sparks.ThreadDetail(tid, includeDiff: syncDiff);
        _detail = isRemote && freshLocal is not null ? freshLocal.MergeHydratedHistory(_detail) : freshLocal;
        PruneSecretDrafts();
        if (_detail?.Thread is { IsRemote: true } rt
            && !_remoteCaps.ContainsKey(rt.EnvironmentId)
            && !_metadataAttempted.Contains(rt.EnvironmentId))
        {
            _ = LoadRemoteMetadataAsync(rt.EnvironmentId);
        }
        var transitioned = RecordRunTransitions(_detail?.Runs ?? []);
        if (isRemote && (syncRemote || transitioned))
        {
            _ = HydrateRemoteThreadDetailAsync(tid, includeDiff: wantsDiff || (transitioned && _inspectorVisible && !_inspectorShowSubagents));
        }
        else if (syncDiff)
        {
            _diffSummary = _detail?.Diff;
            _ = LoadSelectedPatchIfNeededAsync(tid);
        }
        else if ((wantsDiff && isRemote) || (transitioned && _inspectorVisible && !_inspectorShowSubagents))
        {
            _ = RefreshDiffAsync(tid);
        }
        _children = _sparks.ChildThreads(tid);
    }

    private void PruneSecretDrafts()
    {
        if (_secretDrafts.Count == 0)
        {
            return;
        }
        if (_detail is null)
        {
            _secretDrafts.Clear();
            return;
        }
        var activeIds = new HashSet<string>(_sparks.State.ActiveRunIds, StringComparer.Ordinal);
        var liveKeys = new HashSet<string>(_detail.PendingSecretPrompts(activeIds).Select(static p => p.Key), StringComparer.Ordinal);
        foreach (var stale in _secretDrafts.Keys.Where(k => !liveKeys.Contains(k)).ToList())
        {
            _ = _secretDrafts.Remove(stale);
        }
    }

    private bool RecordRunTransitions(IReadOnlyList<SparksRun> runs)
    {
        var sawTerminal = false;
        var next = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var r in runs)
        {
            next[r.Id] = r.Status;
            if (_lastRunStatuses.TryGetValue(r.Id, out var prev)
                && prev is "running" or "waiting_approval"
                && r.Status is not ("running" or "waiting_approval"))
            {
                sawTerminal = true;
            }
        }
        _lastRunStatuses.Clear();
        foreach (var kv in next)
        {
            _lastRunStatuses[kv.Key] = kv.Value;
        }
        return sawTerminal;
    }

    private void ReloadProjectAux()
    {
        if (ActiveProject is not { IsLocalWorkspace: true } proj)
        {
            _projectMcp = null;
            _skills = [];
            return;
        }
        _projectMcp = _sparks.ProjectMcpStatus(proj.Id);
        _skills = _sparks.ListSkills(proj.Id);
    }

    private async Task LoadRemoteMetadataAsync(string envId, bool userInitiated = false)
    {
        if (_isClosing || envId == "local" || _sparks.EnvironmentOf(envId)?.IsOutboundReachable != true || !_loadingMetadata.Add(envId))
        {
            return;
        }
        _ = _metadataAttempted.Add(envId);
        try
        {
            var caps = await _sparks.EnvCapabilitiesAsync(envId, suppressError: !userInitiated);
            if (_isClosing || _sparks.EnvironmentOf(envId) is null)
            {
                return;
            }
            if (caps is not null)
            {
                _remoteCaps[envId] = caps;
            }
            var projects = await _sparks.EnvProjectsListAsync(envId, suppressError: !userInitiated);
            if (_isClosing || _sparks.EnvironmentOf(envId) is null)
            {
                return;
            }
            if (projects is not null)
            {
                _remoteProjects[envId] = projects;
            }
            RenderAll();
        }
        finally
        {
            _ = _loadingMetadata.Remove(envId);
        }
    }

    private async Task RefreshDiffAsync(string threadId)
    {
        var gen = ++_diffGeneration;
        var summary = await _sparks.DiffSummaryAsync(threadId);
        if (_isClosing || gen != _diffGeneration || _selectedThreadId != threadId)
        {
            return;
        }
        _diffSummary = summary;
        await LoadSelectedPatchIfNeededAsync(threadId, gen);
        if (_isClosing || gen != _diffGeneration || _selectedThreadId != threadId)
        {
            return;
        }
        RenderInspector();
    }

    private async Task LoadSelectedPatchIfNeededAsync(string threadId, long? expectedGeneration = null)
    {
        var files = _diffSummary?.Files ?? [];
        if (files.Count == 0)
        {
            _selectedDiffPath = null;
            _selectedDiffPatch = null;
            return;
        }
        if (_selectedDiffPath is null || !files.Any(f => f.Path == _selectedDiffPath))
        {
            _selectedDiffPath = files[0].Path;
        }
        var gen = expectedGeneration ?? _diffGeneration;
        var path = _selectedDiffPath;
        var patch = await _sparks.DiffFileAsync(threadId, path);
        if (!_isClosing && gen == _diffGeneration && _selectedThreadId == threadId && _selectedDiffPath == path)
        {
            _selectedDiffPatch = patch;
            RenderInspector();
        }
    }

    private async Task PickAndAddProjectAsync()
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var folder = await picker.PickSingleFolderAsync();
        if (_isClosing || folder is null)
        {
            return;
        }
        if (_sparks.AddProject(folder.Path) is { } proj)
        {
            _selectedProjectId = proj.Id;
            ReloadProjectAux();
            RenderAll();
        }
    }

    private async Task CreateNewThreadAsync()
    {
        if (_isClosing)
        {
            return;
        }
        if (ActiveProject?.Id is not { } pid)
        {
            await PickAndAddProjectAsync();
            return;
        }
        if (_selectedEnvId != "local")
        {
            if (IsRemoteBusy)
            {
                return;
            }
            var linked = _sparks.LinkedRemoteProjectId(pid, _selectedEnvId);
            BeginBusy();
            RenderAll();
            SparksThread? created;
            try
            {
                created = await _sparks.CreateThreadAsync(pid, environmentId: _selectedEnvId, remoteProjectId: linked);
            }
            finally
            {
                EndBusy();
            }
            if (_isClosing)
            {
                return;
            }
            if (created is not null)
            {
                _tab = SparksTab.Threads;
                SelectThread(created.Id);
            }
            else
            {
                RenderAll();
            }
            return;
        }
        if (_sparks.CreateThread(pid) is { } localThread)
        {
            _tab = SparksTab.Threads;
            SelectThread(localThread.Id);
        }
    }

    private async Task SendOrCancelAsync()
    {
        if (_isClosing)
        {
            return;
        }
        if (ActiveThread is { IsRunning: true } running)
        {
            _ = await _sparks.CancelRunAsync(running.Id);
            if (_isClosing)
            {
                return;
            }
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
            return;
        }
        var text = _composer.Text.Trim();
        if (string.IsNullOrEmpty(text) || IsRemoteBusy)
        {
            return;
        }
        if (_selectedThreadId is null)
        {
            await CreateNewThreadAsync();
            if (_isClosing)
            {
                return;
            }
        }
        if (_selectedThreadId is not { } tid)
        {
            return;
        }
        _composer.Text = "";
        BeginBusy();
        RenderAll();
        SparksRun? run;
        try
        {
            run = await _sparks.StartRunAsync(tid, text);
        }
        finally
        {
            EndBusy();
        }
        if (_isClosing)
        {
            return;
        }
        if (run is null && string.IsNullOrEmpty(_composer.Text))
        {
            _composer.Text = text;
        }
        if (_selectedThreadId == tid)
        {
            ReloadSelectedThread(includeDiff: false);
        }
        RenderAll();
    }

    private void OnComposerKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter
            && Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
                .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down))
        {
            e.Handled = true;
            _ = SendOrCancelAsync();
        }
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Agents.SidebarWidth) });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var sidebar = BuildSidebar();
        Grid.SetColumn(sidebar, 0);
        var leftDiv = NotesLook.Hairline(isVertical: true);
        Grid.SetColumn(leftDiv, 1);

        var center = BuildCenterPane();
        Grid.SetColumn(center, 2);

        var rightDiv = NotesLook.Hairline(isVertical: true);
        Grid.SetColumn(rightDiv, 3);

        BuildInspectorPane();
        Grid.SetColumn(_inspectorHost, 4);

        _root.Children.Add(sidebar);
        _root.Children.Add(leftDiv);
        _root.Children.Add(center);
        _root.Children.Add(rightDiv);
        _root.Children.Add(_inspectorHost);
        return _root;
    }

    private Grid BuildSidebar()
    {
        var g = new Grid { Background = NotesLook.Brush("FlashBgSidebarBrush") };
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new Grid
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
        };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var brand = NotesLook.Line("Flash Sparks", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2);
        _drag.Child = brand;
        Grid.SetColumn(_drag, 0);
        var newBtn = NotesLook.Pill("flash.sparks.new-thread", "New Thread", () => _ = CreateNewThreadAsync());
        newBtn.Content = NotesLook.Glyph(Symbol.Add, FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        Grid.SetColumn(newBtn, 1);
        header.Children.Add(_drag);
        header.Children.Add(newBtn);
        Grid.SetRow(header, 0);

        _navBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        Grid.SetRow(_navBar, 1);

        var selectors = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.S),
        };
        selectors.Children.Add(_projectPickerButton);
        var envRow = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        envRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        envRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(_envPickerButton, 0);
        Grid.SetColumn(_machinesButton, 1);
        envRow.Children.Add(_envPickerButton);
        envRow.Children.Add(_machinesButton);
        selectors.Children.Add(envRow);
        selectors.Children.Add(_searchBox);
        Grid.SetRow(selectors, 2);

        var listScroll = new ScrollViewer
        {
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.S),
            Content = _threadList,
        };
        Grid.SetRow(listScroll, 3);

        var footer = new Border
        {
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(0, FlashTokens.Launcher.DividerWidth, 0, 0),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            Child = _footerStatus,
        };
        Grid.SetRow(footer, 4);

        g.Children.Add(header);
        g.Children.Add(_navBar);
        g.Children.Add(selectors);
        g.Children.Add(listScroll);
        g.Children.Add(footer);
        return g;
    }

    private Grid BuildCenterPane()
    {
        var g = new Grid();
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var barBorder = new Border
        {
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.S, FlashTokens.Space.L, FlashTokens.Space.S),
            Child = _toolbar,
        };
        Grid.SetRow(barBorder, 0);

        var div = NotesLook.Hairline(isVertical: false);
        Grid.SetRow(div, 1);

        Grid.SetRow(_centerHost, 2);

        var composerBox = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.S, FlashTokens.Space.L, FlashTokens.Space.L),
        };
        composerBox.Children.Add(_errorBanner);
        var inputRow = new Grid { ColumnSpacing = FlashTokens.Space.S };
        inputRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        inputRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(_composer, 0);
        Grid.SetColumn(_sendButton, 1);
        inputRow.Children.Add(_composer);
        inputRow.Children.Add(_sendButton);
        composerBox.Children.Add(inputRow);
        Grid.SetRow(composerBox, 3);

        g.Children.Add(barBorder);
        g.Children.Add(div);
        g.Children.Add(_centerHost);
        g.Children.Add(composerBox);
        return g;
    }

    private void BuildInspectorPane()
    {
        _inspectorHost.Width = FlashTokens.Agents.DiffDrawerWidth;
        _inspectorHost.Background = NotesLook.Brush("FlashBgSidebarBrush");
        var g = new Grid();
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var tabs = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.S),
        };
        var changesBtn = NotesLook.Pill("flash.sparks.insp.changes", "Changes", () =>
        {
            _inspectorShowSubagents = false;
            if (_selectedThreadId is { } tid)
            {
                _ = RefreshDiffAsync(tid);
            }
            RenderInspector();
        });
        changesBtn.Content = NotesLook.Line("Changes", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
        var subBtn = NotesLook.Pill("flash.sparks.insp.subagents", "Subagents", () =>
        {
            _inspectorShowSubagents = true;
            RenderInspector();
        });
        subBtn.Content = NotesLook.Line("Subagents", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
        var refreshBtn = NotesLook.Pill("flash.sparks.insp.refresh", "Refresh Diff", () =>
        {
            if (_selectedThreadId is { } tid)
            {
                _ = RefreshDiffAsync(tid);
            }
        });
        refreshBtn.Content = NotesLook.Glyph(Symbol.Refresh, FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        tabs.Children.Add(changesBtn);
        tabs.Children.Add(subBtn);
        tabs.Children.Add(refreshBtn);
        Grid.SetRow(tabs, 0);

        var listScroll = new ScrollViewer
        {
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.S),
            Content = _inspectorList,
        };
        Grid.SetRow(listScroll, 1);

        Grid.SetRow(_diffViewer, 2);

        var actions = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Space.S),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(0, FlashTokens.Launcher.DividerWidth, 0, 0),
        };
        actions.Children.Add(_commitBox);
        var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        var discardBtn = NotesLook.Pill("flash.sparks.discard", "Discard", () => _ = DiscardWorktreeAsync());
        discardBtn.Content = NotesLook.Line("Discard", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
        var commitBtn = NotesLook.Pill("flash.sparks.commit", "Commit", () => _ = CommitWorktreeAsync());
        commitBtn.Content = NotesLook.Line("Commit", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
        btns.Children.Add(discardBtn);
        btns.Children.Add(commitBtn);
        actions.Children.Add(btns);
        Grid.SetRow(actions, 3);

        g.Children.Add(tabs);
        g.Children.Add(listScroll);
        g.Children.Add(_diffViewer);
        g.Children.Add(actions);
        _inspectorHost.Child = g;
    }

    private static Button BuildSelectorButton(string automationId, Symbol icon, TextBlock label)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        row.Children.Add(NotesLook.Glyph(icon, FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush"));
        row.Children.Add(label);
        var btn = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Content = row,
        };
        AutomationProperties.SetAutomationId(btn, automationId);
        return btn;
    }
}
