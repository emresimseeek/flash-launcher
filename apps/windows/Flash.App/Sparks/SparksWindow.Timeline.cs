using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Sparks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Sparks;

internal sealed partial class SparksWindow
{
    private void RenderAll()
    {
        if (_isClosing)
        {
            return;
        }
        RenderNavTabs();
        _projectPickerLabel.Text = ActiveProject?.Name ?? "Select Workspace";
        _envPickerLabel.Text = _sparks.EnvironmentLabel(_selectedEnvId);
        var hasPendingPair = _sparks.State.PendingPairApprovals.Count > 0;
        _machinesButton.Content = NotesLook.Face(
            Symbol.Globe,
            hasPendingPair ? $"Machines ({_sparks.State.PendingPairApprovals.Count})" : "Machines",
            hasPendingPair ? "FlashAccentPaletteOrangeTextBrush" : "FlashTextSecondaryBrush");
        _footerStatus.Text = _sparks.State.Presence.IsIdle ? "Idle" : _sparks.State.Presence.PillTitle;
        _errorBanner.Text = _sparks.ErrorText ?? "";
        _errorBanner.Visibility = string.IsNullOrEmpty(_sparks.ErrorText) ? Visibility.Collapsed : Visibility.Visible;

        RenderThreadList();
        RenderToolbar();
        RenderCenterContent();
        RenderInspector();
        _sendButton.Content = ActiveThread is { IsRunning: true }
            ? NotesLook.Face(Symbol.Stop, "Stop", "FlashStatusDangerBrush")
            : NotesLook.Face(Symbol.Up, IsRemoteBusy ? "Sending\u2026" : "Send", "FlashAccentTextBrush");
        _sendButton.IsEnabled = !IsRemoteBusy || ActiveThread is { IsRunning: true };
    }

    private void RenderNavTabs()
    {
        _navBar.Children.Clear();
        AddNavTab(SparksTab.Threads, "Threads");
        AddNavTab(SparksTab.Mcp, "MCP");
        AddNavTab(SparksTab.Automations, "Auto");
        AddNavTab(SparksTab.Skills, "Skills");
    }

    private void AddNavTab(SparksTab tab, string title)
    {
        var btn = NotesLook.Pill($"flash.sparks.tab.{tab}", title, () =>
        {
            _tab = tab;
            if (tab is SparksTab.Mcp or SparksTab.Skills)
            {
                ReloadProjectAux();
            }
            RenderAll();
        });
        btn.Content = NotesLook.Line(title, "SettingsNote", FlashTokens.Font.Size.SectionHeader,
            _tab == tab ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(btn, _tab == tab, "FlashBgSidebarBrush");
        _navBar.Children.Add(btn);
    }

    private void RenderThreadList()
    {
        _threadList.Children.Clear();
        var roots = _sparks.State.Inbox
            .Where(t => t.ParentThreadId is null && (_selectedProjectId is null || t.ProjectId == _selectedProjectId))
            .ToList();
        if (roots.Count == 0)
        {
            _threadList.Children.Add(NotesLook.Line(
                _sparks.State.Projects.Count == 0 ? "Add a workspace folder to start." : "No threads yet.",
                "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            return;
        }
        foreach (var thr in roots)
        {
            _threadList.Children.Add(BuildThreadRow(thr, isChild: false));
            foreach (var child in _sparks.State.Inbox.Where(c => c.ParentThreadId == thr.Id))
            {
                _threadList.Children.Add(BuildThreadRow(child, isChild: true));
            }
        }
    }

    private Button BuildThreadRow(SparksThread thr, bool isChild)
    {
        var selected = _selectedThreadId == thr.Id;
        var col = new StackPanel { Spacing = FlashTokens.Space.Xs };
        col.Children.Add(NotesLook.Line(thr.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Body));
        var meta = thr.IsRemote
            ? $"{_sparks.EnvironmentLabel(thr.EnvironmentId)} \u00B7 {thr.Driver} \u00B7 {thr.Status}"
            : $"{thr.Driver} \u00B7 {thr.Status}";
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

    private void RenderToolbar()
    {
        _toolbar.Children.Clear();
        if (ActiveThread is not { } thr)
        {
            _toolbar.Children.Add(NotesLook.Line("Select or create a Flash Sparks thread", "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush"));
            return;
        }
        if (thr.IsRemote)
        {
            _toolbar.Children.Add(BuildBadge(_sparks.EnvironmentLabel(thr.EnvironmentId), "FlashAccentTextBrush"));
        }
        if (thr.BranchName is { Length: > 0 } br)
        {
            _toolbar.Children.Add(BuildBadge(br, "FlashTextSecondaryBrush"));
        }
        var driverBtn = NotesLook.Pill("flash.sparks.driver", "Switch Driver", () => ShowDriverMenu(thr));
        driverBtn.Content = NotesLook.Line(thr.Driver, "SettingsNote", FlashTokens.Font.Size.SectionHeader);
        _toolbar.Children.Add(driverBtn);

        var modeBtn = NotesLook.Pill("flash.sparks.mode", "Toggle Plan Mode", () =>
        {
            var next = thr.InteractionMode == "plan" ? "default" : "plan";
            _ = _sparks.UpdateThread(thr.Id, interactionMode: next);
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
        });
        modeBtn.Content = NotesLook.Line(
            thr.InteractionMode == "plan" ? "Plan (Read-Only)" : "Default",
            "SettingsNote",
            FlashTokens.Font.Size.SectionHeader,
            thr.InteractionMode == "plan" ? "FlashAccentPaletteOrangeTextBrush" : "FlashAccentTextBrush");
        _toolbar.Children.Add(modeBtn);

        if (!thr.IsRemote && _sparks.OutboundEnvironments.Count > 0)
        {
            var handoffBtn = NotesLook.Pill("flash.sparks.handoff", "Hand Off Thread", () => _ = OpenHandoffDialogAsync(thr));
            handoffBtn.Content = NotesLook.Face(Symbol.Forward, "Hand Off", "FlashAccentTextBrush");
            _toolbar.Children.Add(handoffBtn);
        }

        var inspBtn = NotesLook.Pill("flash.sparks.inspector", "Toggle Inspector", () =>
        {
            _inspectorVisible = !_inspectorVisible;
            RenderInspector();
        });
        inspBtn.Content = NotesLook.Line(_inspectorVisible ? "Hide Inspector" : "Inspector", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
        _toolbar.Children.Add(inspBtn);
    }

    private void RenderCenterContent()
    {
        switch (_tab)
        {
            case SparksTab.Threads:
                RenderTimeline();
                if (!ReferenceEquals(_centerHost.Child, _timelineScroll))
                {
                    _centerHost.Child = _timelineScroll;
                }
                break;
            case SparksTab.Mcp:
                _centerHost.Child = BuildMcpPanel();
                break;
            case SparksTab.Automations:
                _centerHost.Child = BuildAutomationsPanel();
                break;
            case SparksTab.Skills:
                _centerHost.Child = BuildSkillsPanel();
                break;
        }
    }

    private void RenderTimeline()
    {
        if (ActiveThread is not { } thr || _detail is null)
        {
            _mountedSecretBoxes.Clear();
            _renderedSecretKeys.Clear();
            _timeline.Children.Clear();
            var empty = new StackPanel { Spacing = FlashTokens.Space.S };
            empty.Children.Add(NotesLook.Line("Flash Sparks", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2));
            empty.Children.Add(NotesLook.Line(
                "Autonomous multi-agent coding workspace with isolated git worktrees, unified MCP Gateway, and multi-machine E2EE remote execution.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush"));
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            var addProj = NotesLook.Pill("flash.sparks.empty.add", "Add Workspace", () => _ = PickAndAddProjectAsync());
            addProj.Content = NotesLook.Line("Add Workspace", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            var newThr = NotesLook.Pill("flash.sparks.empty.new", "New Thread", () => _ = CreateNewThreadAsync());
            newThr.Content = NotesLook.Line("New Thread", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
            actions.Children.Add(addProj);
            actions.Children.Add(newThr);
            empty.Children.Add(actions);
            _timeline.Children.Add(empty);
            return;
        }

        var activeIds = new HashSet<string>(_sparks.State.ActiveRunIds, StringComparer.Ordinal);
        var pendingSecrets = _detail.PendingSecretPrompts(activeIds);
        var nextSecretKeys = new HashSet<string>(pendingSecrets.Select(static p => p.Key), StringComparer.Ordinal);
        if (_mountedSecretBoxes.Values.Any(static b => b.FocusState != FocusState.Unfocused)
            && nextSecretKeys.SetEquals(_renderedSecretKeys))
        {
            // Keep the focused PasswordBox mounted so 30ms streaming ticks do not interrupt typing.
            return;
        }

        _mountedSecretBoxes.Clear();
        _renderedSecretKeys.Clear();
        _timeline.Children.Clear();

        if (_projectMcp is { UntrustedSha256Hex: { Length: > 0 } sha } mcp && mcp.ProjectId == thr.ProjectId)
        {
            var banner = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            banner.Children.Add(NotesLook.Line($"Untrusted .mcp.json ({mcp.UntrustedServerCount} server(s))", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashAccentPaletteOrangeTextBrush"));
            var trustBtn = NotesLook.Pill("flash.sparks.trust-mcp", "Approve Trust", () =>
            {
                _ = _sparks.ApproveProjectMcpTrust(mcp.ProjectId, sha);
                ReloadProjectAux();
                RenderAll();
            });
            trustBtn.Content = NotesLook.Line("Trust", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
            banner.Children.Add(trustBtn);
            _timeline.Children.Add(WrapCard(banner));
        }

        foreach (var run in _detail.Runs)
        {
            _timeline.Children.Add(BuildRunCard(run, _detail));
        }
        foreach (var appr in _detail.Approvals.Where(static a => a.IsPending))
        {
            _timeline.Children.Add(BuildApprovalCard(appr, thr));
        }
        foreach (var sec in pendingSecrets)
        {
            _timeline.Children.Add(BuildSecretCard(sec, thr));
        }
    }

    private Border BuildRunCard(SparksRun run, SparksThreadDetail detail)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        var promptLine = NotesLook.Line(run.Prompt, "SettingsBodyMedium", FlashTokens.Font.Size.Body);
        promptLine.TextWrapping = TextWrapping.Wrap;
        stack.Children.Add(promptLine);
        stack.Children.Add(NotesLook.Line($"{run.Driver} \u00B7 {run.Status}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));

        var events = detail.MergedEvents(run.Id);
        foreach (var ev in events.Where(static e => e.Type is "tool_call_started" or "tool_call_completed"))
        {
            var label = $"{ev.ToolName ?? "tool"}: {ev.Summary ?? ev.OutputSummary ?? ev.Type}";
            stack.Children.Add(NotesLook.Line(label, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }

        var replyText = detail.LiveText.TryGetValue(run.Id, out var lt) && !string.IsNullOrEmpty(lt)
            ? lt
            : string.Concat(events.Where(static e => e.Type == "text_delta").Select(static e => e.Delta ?? ""));
        if (!string.IsNullOrEmpty(replyText))
        {
            var reply = new TextBlock
            {
                Text = replyText,
                TextWrapping = TextWrapping.Wrap,
                IsTextSelectionEnabled = true,
                FontSize = FlashTokens.Font.Size.Body,
                Foreground = NotesLook.Brush("FlashTextPrimaryBrush"),
            };
            stack.Children.Add(reply);
        }
        if (run.ErrorMessage is { Length: > 0 } err)
        {
            var errLine = NotesLook.Line(err, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
            errLine.TextWrapping = TextWrapping.Wrap;
            stack.Children.Add(errLine);
        }
        return WrapCard(stack);
    }

    private Border BuildApprovalCard(SparksApproval appr, SparksThread thr)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        var origin = thr.IsRemote ? $" \u00B7 {_sparks.EnvironmentLabel(thr.EnvironmentId)}" : "";
        stack.Children.Add(NotesLook.Line(
            $"Approval Required \u00B7 {appr.ToolName}{origin} ({appr.Risk.ToUpperInvariant()})",
            "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashAccentPaletteOrangeTextBrush"));
        var summary = NotesLook.Line(appr.Summary, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        summary.TextWrapping = TextWrapping.Wrap;
        stack.Children.Add(summary);

        var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        btns.Children.Add(DecisionButton("Deny", "deny", appr.Id, "FlashStatusDangerBrush"));
        btns.Children.Add(DecisionButton("Allow Once", "allow_once", appr.Id, "FlashAccentTextBrush"));
        if (appr.CanAllowThread)
        {
            btns.Children.Add(DecisionButton("Allow Thread", "allow_thread", appr.Id, "FlashTextPrimaryBrush"));
        }
        stack.Children.Add(btns);
        return WrapCard(stack);
    }

    private Button DecisionButton(string label, string decision, string approvalId, string brush)
    {
        var btn = NotesLook.Pill($"flash.sparks.approve.{decision}", label, async () =>
        {
            _ = await _sparks.DecideApprovalAsync(approvalId, decision);
            if (_isClosing)
            {
                return;
            }
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
        });
        btn.Content = NotesLook.Line(label, "SettingsNote", FlashTokens.Font.Size.SectionHeader, brush);
        return btn;
    }

    private Border BuildSecretCard(SparksPendingSecretPrompt prompt, SparksThread thr)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        var origin = thr.IsRemote ? $" \u00B7 {_sparks.EnvironmentLabel(thr.EnvironmentId)}" : "";
        stack.Children.Add(NotesLook.Line($"Private Secret Requested \u00B7 {prompt.Label}{origin}", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashAccentPaletteOrangeTextBrush"));
        stack.Children.Add(NotesLook.Line(
            thr.IsRemote
                ? "Sent end-to-end encrypted (padded) directly into remote process RAM; never saved to disk or history."
                : "Delivered strictly in-memory; never saved to disk, SQLite, or chat history.",
            "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));

        var box = new PasswordBox
        {
            PlaceholderText = "Enter private secret\u2026",
            Password = _secretDrafts.GetValueOrDefault(prompt.Key, ""),
        };
        box.PasswordChanged += (_, _) => _secretDrafts[prompt.Key] = box.Password;
        _mountedSecretBoxes[prompt.Key] = box;
        _ = _renderedSecretKeys.Add(prompt.Key);

        var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        var denyBtn = NotesLook.Pill("flash.sparks.secret.deny", "Deny", async () =>
        {
            box.Password = string.Empty;
            _ = _secretDrafts.Remove(prompt.Key);
            _ = await _sparks.DenySecretAsync(prompt.RunId, prompt.RequestId);
            if (_isClosing)
            {
                return;
            }
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
        });
        denyBtn.Content = NotesLook.Line("Deny", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
        var submitBtn = NotesLook.Pill("flash.sparks.secret.submit", "Submit", async () =>
        {
            var val = box.Password;
            if (string.IsNullOrEmpty(val))
            {
                return;
            }
            box.Password = string.Empty;
            _ = _secretDrafts.Remove(prompt.Key);
            _ = await _sparks.SubmitSecretAsync(prompt.RunId, prompt.RequestId, val);
            if (_isClosing)
            {
                return;
            }
            ReloadSelectedThread(includeDiff: false);
            RenderAll();
        });
        submitBtn.Content = NotesLook.Line("Submit", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
        btns.Children.Add(denyBtn);
        btns.Children.Add(submitBtn);
        stack.Children.Add(box);
        stack.Children.Add(btns);
        return WrapCard(stack);
    }

    private void RenderInspector()
    {
        _inspectorHost.Visibility = _inspectorVisible && _tab == SparksTab.Threads ? Visibility.Visible : Visibility.Collapsed;
        _inspectorList.Children.Clear();
        if (_inspectorShowSubagents)
        {
            _diffViewer.Text = "";
            if (_children.Count == 0)
            {
                _inspectorList.Children.Add(NotesLook.Line("No delegated subagents for this thread.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
                return;
            }
            foreach (var ch in _children)
            {
                var row = new StackPanel { Spacing = FlashTokens.Space.Xs };
                row.Children.Add(NotesLook.Line($"{(string.IsNullOrEmpty(ch.Role) ? "Subagent" : ch.Role)} \u00B7 {ch.Status}", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader));
                if (!string.IsNullOrEmpty(ch.SummaryExcerpt))
                {
                    row.Children.Add(NotesLook.Line(ch.SummaryExcerpt, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
                }
                var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
                var openBtn = NotesLook.Pill($"flash.sparks.child.open.{ch.Id}", "Open Thread", () => SelectThread(ch.Id));
                openBtn.Content = NotesLook.Line("Open Thread", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
                actions.Children.Add(openBtn);
                if (ch.Status == "running")
                {
                    var stopBtn = NotesLook.Pill($"flash.sparks.child.stop.{ch.Id}", "Stop", async () =>
                    {
                        _ = await _sparks.CancelChildAsync(ch.Id);
                        if (_isClosing)
                        {
                            return;
                        }
                        ReloadSelectedThread(includeDiff: false);
                        RenderAll();
                    });
                    stopBtn.Content = NotesLook.Line("Stop", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
                    actions.Children.Add(stopBtn);
                }
                row.Children.Add(actions);
                _inspectorList.Children.Add(WrapCard(row));
            }
            return;
        }

        var files = _diffSummary?.Files ?? [];
        if (files.Count == 0)
        {
            _inspectorList.Children.Add(NotesLook.Line("No uncommitted diff changes.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            _diffViewer.Text = "";
            return;
        }
        foreach (var file in files)
        {
            var btn = NotesLook.Pill($"flash.sparks.diff.{file.Path}", file.Path, async () =>
            {
                _selectedDiffPath = file.Path;
                if (_selectedThreadId is { } tid)
                {
                    var gen = ++_diffGeneration;
                    var patch = await _sparks.DiffFileAsync(tid, file.Path);
                    if (_isClosing || gen != _diffGeneration || _selectedThreadId != tid || _selectedDiffPath != file.Path)
                    {
                        return;
                    }
                    _selectedDiffPatch = patch;
                    RenderInspector();
                }
            });
            btn.HorizontalAlignment = HorizontalAlignment.Stretch;
            btn.HorizontalContentAlignment = HorizontalAlignment.Left;
            btn.Content = NotesLook.Line($"{file.Path} (+{file.Insertions}/-{file.Deletions})", "SettingsNote", FlashTokens.Font.Size.SectionHeader,
                _selectedDiffPath == file.Path ? "FlashAccentTextBrush" : "FlashTextPrimaryBrush");
            _inspectorList.Children.Add(btn);
        }
        _diffViewer.Text = _selectedDiffPatch?.Patch ?? "";
    }

    private ScrollViewer BuildMcpPanel()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.M, Padding = new Thickness(FlashTokens.Space.L) };
        stack.Children.Add(NotesLook.Line("Unified MCP Gateway Scope", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2));
        if (_projectMcp is { } mcp)
        {
            foreach (var srv in mcp.GlobalEnabledServers)
            {
                var active = mcp.ActiveServers.Contains(srv);
                var toggle = new ToggleSwitch { Header = srv, IsOn = active };
                toggle.Toggled += (_, _) =>
                {
                    _ = _sparks.SetProjectMcpOverride(mcp.ProjectId, srv, toggle.IsOn);
                    ReloadProjectAux();
                };
                stack.Children.Add(toggle);
            }
        }
        else
        {
            stack.Children.Add(NotesLook.Line("Select a workspace to manage MCP server scope.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        }
        return new ScrollViewer { Content = stack };
    }

    private ScrollViewer BuildAutomationsPanel()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.M, Padding = new Thickness(FlashTokens.Space.L) };
        stack.Children.Add(NotesLook.Line("Scheduled Automations", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2));
        if (_sparks.State.Automations.Count == 0)
        {
            stack.Children.Add(NotesLook.Line("No automations configured yet.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        }
        else
        {
            foreach (var auto in _sparks.State.Automations)
            {
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.M };
                row.Children.Add(NotesLook.Line($"{auto.Name} ({auto.Driver})", "SettingsBodyMedium", FlashTokens.Font.Size.Body));
                var runBtn = NotesLook.Pill($"flash.sparks.auto.run.{auto.Id}", "Run Now", () =>
                {
                    if (_sparks.RunAutomationNow(auto.Id) is { } tid)
                    {
                        _tab = SparksTab.Threads;
                        SelectThread(tid);
                    }
                });
                runBtn.Content = NotesLook.Line("Run Now", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
                row.Children.Add(runBtn);
                stack.Children.Add(WrapCard(row));
            }
        }
        return new ScrollViewer { Content = stack };
    }

    private ScrollViewer BuildSkillsPanel()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.M, Padding = new Thickness(FlashTokens.Space.L) };
        stack.Children.Add(NotesLook.Line("Workspace & User Skills", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2));
        if (_skills.Count == 0)
        {
            stack.Children.Add(NotesLook.Line("No SKILL.md files discovered.", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        }
        else
        {
            foreach (var skill in _skills)
            {
                var row = new StackPanel { Spacing = FlashTokens.Space.Xs };
                row.Children.Add(NotesLook.Line(skill.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Body));
                row.Children.Add(NotesLook.Line(skill.Description, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
                var useBtn = NotesLook.Pill($"flash.sparks.skill.{skill.Id}", $"Use @{skill.Id}", () =>
                {
                    _composer.Text += (string.IsNullOrEmpty(_composer.Text) ? "" : " ") + $"@{skill.Id} ";
                    _tab = SparksTab.Threads;
                    RenderAll();
                });
                useBtn.Content = NotesLook.Line($"Use @{skill.Id}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
                row.Children.Add(useBtn);
                stack.Children.Add(WrapCard(row));
            }
        }
        return new ScrollViewer { Content = stack };
    }

    private void ShowProjectMenu()
    {
        var flyout = new MenuFlyout();
        var all = new MenuFlyoutItem { Text = "All Workspaces" };
        all.Click += (_, _) =>
        {
            _selectedProjectId = null;
            ReloadProjectAux();
            RenderAll();
        };
        flyout.Items.Add(all);
        flyout.Items.Add(new MenuFlyoutSeparator());
        foreach (var proj in _sparks.State.Projects)
        {
            var item = new MenuFlyoutItem { Text = proj.Name };
            item.Click += (_, _) =>
            {
                _selectedProjectId = proj.Id;
                ReloadProjectAux();
                RenderAll();
            };
            flyout.Items.Add(item);
        }
        flyout.Items.Add(new MenuFlyoutSeparator());
        var add = new MenuFlyoutItem { Text = "Add Workspace Folder\u2026" };
        add.Click += (_, _) => _ = PickAndAddProjectAsync();
        flyout.Items.Add(add);
        flyout.ShowAt(_projectPickerButton);
    }

    private void ShowEnvironmentMenu()
    {
        var flyout = new MenuFlyout();
        var local = new MenuFlyoutItem { Text = "This PC (Local)" };
        local.Click += (_, _) =>
        {
            _selectedEnvId = "local";
            RenderAll();
        };
        flyout.Items.Add(local);
        if (_sparks.OutboundEnvironments.Count > 0)
        {
            flyout.Items.Add(new MenuFlyoutSeparator());
            foreach (var env in _sparks.OutboundEnvironments)
            {
                var item = new MenuFlyoutItem { Text = $"{env.Label} ({(env.IsOnline ? "Online" : env.Status)})" };
                item.Click += (_, _) =>
                {
                    _selectedEnvId = env.Id;
                    _ = _metadataAttempted.Remove(env.Id);
                    _ = LoadRemoteMetadataAsync(env.Id, userInitiated: true);
                    RenderAll();
                };
                flyout.Items.Add(item);
            }
        }
        flyout.Items.Add(new MenuFlyoutSeparator());
        var manage = new MenuFlyoutItem { Text = "Machines & Pairing\u2026" };
        manage.Click += (_, _) => _ = OpenMachinesDialogAsync();
        flyout.Items.Add(manage);
        flyout.ShowAt(_envPickerButton);
    }

    private void ShowDriverMenu(SparksThread thr)
    {
        var flyout = new MenuFlyout();
        IReadOnlyList<(string Id, string Label)> choices = thr.IsRemote && _remoteCaps.TryGetValue(thr.EnvironmentId, out var caps) && caps.Drivers.Count > 0
            ? caps.Drivers.Select(d => (d.Id, d.Available ? d.Label : $"{d.Label} (Unavailable)")).ToList()
            : [("native", "Flash Native"), ("claude_cli", "Claude Code CLI"), ("codex_cli", "Codex CLI"), ("agy_cli", "Agy CLI"), ("acp_stdio", "ACP Stdio")];
        foreach (var (id, label) in choices)
        {
            var item = new MenuFlyoutItem { Text = label };
            item.Click += (_, _) =>
            {
                _ = _sparks.SwitchDriver(thr.Id, id);
                ReloadSelectedThread(includeDiff: false);
                RenderAll();
            };
            flyout.Items.Add(item);
        }
        flyout.ShowAt(_toolbar);
    }

    private async Task CommitWorktreeAsync()
    {
        if (_isClosing || _selectedThreadId is not { } tid)
        {
            return;
        }
        var msg = _commitBox.Text.Trim();
        if (string.IsNullOrEmpty(msg) || IsRemoteBusy)
        {
            return;
        }
        _commitBox.Text = "";
        BeginBusy();
        bool ok;
        try
        {
            ok = await _sparks.CommitWorktreeAsync(tid, msg);
        }
        finally
        {
            EndBusy();
        }
        if (_isClosing)
        {
            return;
        }
        if (ok)
        {
            if (_selectedThreadId == tid)
            {
                await RefreshDiffAsync(tid);
            }
        }
        else if (string.IsNullOrEmpty(_commitBox.Text))
        {
            _commitBox.Text = msg;
        }
        if (!_isClosing)
        {
            RenderAll();
        }
    }

    private async Task DiscardWorktreeAsync()
    {
        if (_isClosing || _selectedThreadId is not { } tid || IsRemoteBusy)
        {
            return;
        }
        BeginBusy();
        try
        {
            _ = await _sparks.DiscardWorktreeAsync(tid);
        }
        finally
        {
            EndBusy();
        }
        if (_isClosing)
        {
            return;
        }
        if (_selectedThreadId == tid)
        {
            await RefreshDiffAsync(tid);
        }
        if (!_isClosing)
        {
            RenderAll();
        }
    }

    private static Border BuildBadge(string text, string brushKey) => new()
    {
        Background = NotesLook.Brush("FlashBgCardBrush"),
        BorderBrush = NotesLook.Brush("FlashStrokeControlBrush"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
        Child = NotesLook.Line(text, "SettingsNote", FlashTokens.Font.Size.SectionHeader, brushKey),
    };

    private static Border WrapCard(UIElement child) => new()
    {
        Background = NotesLook.Brush("FlashBgCardBrush"),
        BorderBrush = NotesLook.Brush("FlashStrokeControlBrush"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        CornerRadius = new CornerRadius(FlashTokens.Agents.CardRadius),
        Padding = new Thickness(FlashTokens.Space.M),
        Child = child,
    };
}
