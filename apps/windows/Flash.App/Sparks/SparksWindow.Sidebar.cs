using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Sparks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Sparks;

internal sealed partial class SparksWindow
{
    private void RenderThreadList()
    {
        _threadList.Children.Clear();
        var peers = _sparks.OutboundEnvironments;
        if (peers.Count == 0)
        {
            var localRoots = FilteredRootThreadsForEnvironment("local");
            if (localRoots.Count == 0)
            {
                _threadList.Children.Add(NotesLook.Line(
                    _sparks.LocalProjects.Count == 0 ? "Add a workspace folder to start." : "No threads yet.",
                    "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
                return;
            }
            AddThreadRows(localRoots, showProjectTag: _selectedProjectId is null);
            return;
        }

        // T3 Connect unified multi-machine sidebar: This PC + each paired outbound peer.
        AddMachineSection(
            envId: "local",
            label: "This PC",
            isOnline: true,
            env: null);
        foreach (var peer in peers)
        {
            AddMachineSection(
                envId: peer.Id,
                label: peer.Label,
                isOnline: peer.IsOnline,
                env: peer);
        }
    }

    private void AddMachineSection(string envId, string label, bool isOnline, SparksEnvironment? env)
    {
        var collapsed = _collapsedEnvs.Contains(envId);
        var roots = FilteredRootThreadsForEnvironment(envId);
        var activeCount = CountActiveInEnvironment(envId);

        var header = new Grid
        {
            ColumnSpacing = FlashTokens.Space.Xs,
            Padding = new Thickness(0, FlashTokens.Space.S, 0, FlashTokens.Space.Xs),
        };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var toggleContent = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        toggleContent.Children.Add(NotesLook.Line(
            collapsed ? "\u25B8" : "\u25BE",
            "SettingsNote",
            FlashTokens.Font.Size.SectionHeader,
            "FlashTextTertiaryBrush"));
        toggleContent.Children.Add(NotesLook.Line(
            "\u25CF",
            "SettingsNote",
            FlashTokens.Font.Size.SectionHeader,
            isOnline ? "FlashStatusSuccessBrush" : "FlashTextTertiaryBrush"));
        var titleText = activeCount > 0 ? $"{label} ({activeCount})" : label;
        toggleContent.Children.Add(NotesLook.Line(titleText, "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader));

        var toggleBtn = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(FlashTokens.Space.Xs),
            Content = toggleContent,
        };
        toggleBtn.Click += (_, _) =>
        {
            if (!_collapsedEnvs.Add(envId))
            {
                _ = _collapsedEnvs.Remove(envId);
            }
            RenderThreadList();
        };
        Grid.SetColumn(toggleBtn, 0);
        header.Children.Add(toggleBtn);

        if (env is not null)
        {
            var syncing = _syncingEnvs.Contains(env.Id);
            var syncBtn = NotesLook.Pill($"flash.sparks.sync.{env.Id}", $"Sync {env.Label}", () => _ = SyncRemoteSessionsAsync(env.Id, userInitiated: true));
            syncBtn.Content = NotesLook.Glyph(Symbol.Refresh, FlashTokens.Font.Size.SectionHeader,
                syncing ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
            syncBtn.IsEnabled = !syncing;
            Grid.SetColumn(syncBtn, 1);
            header.Children.Add(syncBtn);

            var addBtn = NotesLook.Pill($"flash.sparks.remote-new.{env.Id}", $"New Session on {env.Label}", () => ShowRemoteProjectCreateMenu(env, header));
            addBtn.Content = NotesLook.Glyph(Symbol.Add, FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
            Grid.SetColumn(addBtn, 2);
            header.Children.Add(addBtn);
        }

        _threadList.Children.Add(header);
        if (collapsed)
        {
            return;
        }
        if (roots.Count == 0)
        {
            var emptyText = env is null
                ? "No local threads."
                : _remoteCaps.TryGetValue(env.Id, out var caps) && !caps.ShareLocalSessions
                    ? $"Enable Share Local Sessions on {env.Label} or click +."
                    : "No sessions synced yet.";
            _threadList.Children.Add(NotesLook.Line(
                emptyText,
                "SettingsNote",
                FlashTokens.Font.Size.SectionHeader,
                "FlashTextTertiaryBrush"));
            return;
        }
        AddThreadRows(roots, showProjectTag: true);
    }

    private void ShowRemoteProjectCreateMenu(SparksEnvironment env, FrameworkElement anchor)
    {
        if (!_remoteProjects.TryGetValue(env.Id, out var projects) || projects.Count == 0)
        {
            _ = _metadataAttempted.Remove(env.Id);
            _ = LoadRemoteMetadataAsync(env.Id, userInitiated: true);
            return;
        }
        var flyout = new MenuFlyout();
        foreach (var proj in projects)
        {
            var item = new MenuFlyoutItem { Text = $"{proj.Name} ({proj.DefaultBranch})" };
            item.Click += (_, _) => _ = CreateThreadOnRemoteAsync(env.Id, proj.Id, proj.Name);
            flyout.Items.Add(item);
        }
        flyout.ShowAt(anchor);
    }

    private IReadOnlyList<SparksThread> FilteredRootThreadsForEnvironment(string envId)
    {
        var query = _searchBox.Text.Trim();
        var isLocal = envId == "local";
        return _sparks.State.Inbox
            .Where(t =>
                t.ParentThreadId is null
                && (isLocal ? !t.IsRemote : t.EnvironmentId == envId)
                && (!isLocal || _selectedProjectId is null || t.ProjectId == _selectedProjectId)
                && (string.IsNullOrEmpty(query) || ThreadOrChildrenMatch(t, query)))
            .ToList();
    }

    private bool ThreadOrChildrenMatch(SparksThread root, string query)
    {
        if (MatchesSearch(root, query))
        {
            return true;
        }
        return _sparks.State.Inbox.Any(c => c.ParentThreadId == root.Id && MatchesSearch(c, query));
    }

    private bool MatchesSearch(SparksThread thr, string query)
    {
        if (thr.Title.Contains(query, StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        if (thr.BranchName is { Length: > 0 } br && br.Contains(query, StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        var projName = _sparks.ProjectName(thr.ProjectId);
        if (!string.IsNullOrEmpty(projName) && projName.Contains(query, StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        return _sparks.EnvironmentLabel(thr.EnvironmentId).Contains(query, StringComparison.OrdinalIgnoreCase);
    }

    private int CountActiveInEnvironment(string envId)
    {
        var isLocal = envId == "local";
        return _sparks.State.Inbox.Count(t =>
            t.IsRunning && (isLocal ? !t.IsRemote : t.EnvironmentId == envId));
    }

    private void AddThreadRows(IReadOnlyList<SparksThread> roots, bool showProjectTag)
    {
        var query = _searchBox.Text.Trim();
        foreach (var thr in roots)
        {
            _threadList.Children.Add(BuildThreadRow(thr, isChild: false, showProjectTag: showProjectTag));
            foreach (var child in _sparks.State.Inbox.Where(c =>
                c.ParentThreadId == thr.Id
                && (string.IsNullOrEmpty(query) || MatchesSearch(c, query))))
            {
                _threadList.Children.Add(BuildThreadRow(child, isChild: true, showProjectTag: false));
            }
        }
    }

    private Button BuildThreadRow(SparksThread thr, bool isChild, bool showProjectTag)
    {
        var selected = _selectedThreadId == thr.Id;
        var col = new StackPanel { Spacing = FlashTokens.Space.Xs };
        col.Children.Add(NotesLook.Line(thr.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Body));
        var projName = showProjectTag ? _sparks.ProjectName(thr.ProjectId) : "";
        var meta = string.IsNullOrEmpty(projName)
            ? $"{thr.Driver} \u00B7 {thr.Status}"
            : $"{projName} \u00B7 {thr.Driver} \u00B7 {thr.Status}";
        col.Children.Add(NotesLook.Line(meta, "SettingsNote", FlashTokens.Font.Size.SectionHeader,
            thr.IsRemote ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush"));
        var btn = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(isChild ? FlashTokens.Space.L : 0, 0, 0, 0),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Background = NotesLook.Brush(selected ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush"),
            Content = col,
        };
        btn.Click += (_, _) => SelectThread(thr.Id);
        return btn;
    }

    private async Task HydrateRemoteThreadDetailAsync(string threadId, bool includeDiff)
    {
        var gen = ++_detailGeneration;
        var fresh = await _sparks.ThreadDetailAsync(threadId, includeDiff: includeDiff, syncRemote: true, suppressError: true);
        if (_isClosing || gen != _detailGeneration || _selectedThreadId != threadId || fresh is null)
        {
            return;
        }
        _detail = fresh;
        PruneSecretDrafts();
        _ = RecordRunTransitions(fresh.Runs);
        if (includeDiff)
        {
            var diffGen = ++_diffGeneration;
            _diffSummary = fresh.Diff;
            _ = LoadSelectedPatchIfNeededAsync(threadId, diffGen);
        }
        _children = _sparks.ChildThreads(threadId);
        RenderAll();
    }

    private async Task SyncRemoteSessionsAsync(string envId, bool userInitiated = false)
    {
        if (_isClosing || envId == "local" || _sparks.EnvironmentOf(envId)?.IsOutboundReachable != true || !_syncingEnvs.Add(envId))
        {
            return;
        }
        RenderThreadList();
        try
        {
            _ = await _sparks.EnvSyncSessionsAsync(envId, suppressError: !userInitiated);
            if (_isClosing || _sparks.EnvironmentOf(envId) is null)
            {
                return;
            }
            _ = _metadataAttempted.Remove(envId);
            await LoadRemoteMetadataAsync(envId, userInitiated: userInitiated);
        }
        finally
        {
            _ = _syncingEnvs.Remove(envId);
            if (!_isClosing)
            {
                RenderAll();
            }
        }
    }

    private async Task CreateThreadOnRemoteAsync(string envId, string remoteProjectId, string remoteProjectName)
    {
        if (_isClosing || IsRemoteBusy)
        {
            return;
        }
        BeginBusy();
        RenderAll();
        SparksThread? created;
        try
        {
            created = await _sparks.CreateThreadAsync(
                projectId: null,
                environmentId: envId,
                remoteProjectId: remoteProjectId,
                remoteProjectName: remoteProjectName);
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
    }
}
