using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.Sparks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace Flash.App.Sparks;

internal sealed partial class SparksWindow
{
    private async Task OpenMachinesDialogAsync()
    {
        if (_dialogOpen || _isClosing || _root.XamlRoot is null)
        {
            return;
        }
        _dialogOpen = true;
        var dialogClosed = false;
        var hostStatus = _sparks.EnvHostStatus();
        foreach (var env in _sparks.OutboundEnvironments)
        {
            if (!_metadataAttempted.Contains(env.Id))
            {
                _ = LoadRemoteMetadataAsync(env.Id);
            }
        }
        SparksTailscaleStatus? tsStatus = null;
        SparksFlashLinkResult? generatedLink = null;
        SparksPairBeginResult? activeSas = null;
        CancellationTokenSource? sasCts = null;
        var notice = "";

        var body = new StackPanel { Spacing = FlashTokens.Space.M };
        var endpointBox = new TextBox { PlaceholderText = "https://mac.tailnet.ts.net:18443" };
        var labelBox = new TextBox { PlaceholderText = "Label (optional)" };
        var linkBox = new PasswordBox { PlaceholderText = "flash-link://pair/v1?ep=...&fp=...#..." };

        static void Detach(FrameworkElement element) => (element.Parent as Panel)?.Children.Remove(element);

        CancellationToken? ReplaceSasCts(bool createNew)
        {
            var prev = sasCts;
            sasCts = createNew && !dialogClosed && !_isClosing ? new CancellationTokenSource() : null;
            if (prev is not null)
            {
                try
                {
                    prev.Cancel();
                }
                catch (ObjectDisposedException)
                {
                }
                prev.Dispose();
            }
            return sasCts?.Token;
        }

        void Rebuild()
        {
            if (dialogClosed || _isClosing)
            {
                return;
            }
            Detach(endpointBox);
            Detach(labelBox);
            Detach(linkBox);
            body.Children.Clear();
            if (!string.IsNullOrEmpty(notice))
            {
                body.Children.Add(NotesLook.Line(notice, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush"));
            }
            if (!string.IsNullOrEmpty(_sparks.ErrorText))
            {
                body.Children.Add(NotesLook.Line(_sparks.ErrorText, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush"));
            }

            // Incoming Host visual SAS approval cards
            foreach (var req in _sparks.State.PendingPairApprovals)
            {
                var card = new StackPanel { Spacing = FlashTokens.Space.Xs };
                card.Children.Add(NotesLook.Line($"Incoming: {req.ClientName} ({req.ClientOs})", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashAccentPaletteOrangeTextBrush"));
                card.Children.Add(NotesLook.Line($"Verification Code: {req.SasCode}", "SettingsBodyMedium", FlashTokens.Font.Size.Heading2));
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
                var rejectBtn = NotesLook.Pill($"flash.sparks.sas.reject.{req.PairId}", "Reject", () =>
                {
                    _ = _sparks.EnvPairReject(req.PairId);
                    hostStatus = _sparks.EnvHostStatus();
                    Rebuild();
                });
                rejectBtn.Content = NotesLook.Line("Reject", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
                var approveBtn = NotesLook.Pill($"flash.sparks.sas.approve.{req.PairId}", "Approve Link", () =>
                {
                    _ = _sparks.EnvPairApprove(req.PairId);
                    hostStatus = _sparks.EnvHostStatus();
                    notice = "Approved remote machine link";
                    Rebuild();
                });
                approveBtn.Content = NotesLook.Line("Approve Link", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
                row.Children.Add(rejectBtn);
                row.Children.Add(approveBtn);
                card.Children.Add(row);
                body.Children.Add(WrapCard(card));
            }

            // Share This PC (Host Mode)
            var hostCard = new StackPanel { Spacing = FlashTokens.Space.S };
            hostCard.Children.Add(NotesLook.Line(
                _sparks.State.RemoteHostRunning ? "Share This PC (Host Running)" : "Share This PC (Host Stopped)",
                "SettingsBodyMedium", FlashTokens.Font.Size.Body));
            if (hostStatus?.LoopbackUrl is { Length: > 0 } lb)
            {
                hostCard.Children.Add(NotesLook.Line($"Loopback: {lb}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            }
            if (_sparks.State.TailscaleServeUrl is { Length: > 0 } tsUrl)
            {
                hostCard.Children.Add(NotesLook.Line($"Tailscale Serve: {tsUrl}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusSuccessBrush"));
            }

            var hostBtns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            var toggleHost = NotesLook.Pill("flash.sparks.host.toggle", "Toggle Host", async () =>
            {
                if (_sparks.State.RemoteHostRunning)
                {
                    generatedLink = null;
                    hostStatus = await _sparks.EnvHostStopAsync();
                    notice = "Stopped local remote host daemon";
                }
                else
                {
                    hostStatus = _sparks.EnvHostStart();
                    notice = "Started loopback remote host daemon";
                }
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                Rebuild();
            });
            toggleHost.Content = NotesLook.Line(_sparks.State.RemoteHostRunning ? "Stop Host" : "Start Host", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            hostBtns.Children.Add(toggleHost);

            var tsServeBtn = NotesLook.Pill("flash.sparks.host.tailscale", "Toggle Tailscale Serve", async () =>
            {
                if (_sparks.State.TailscaleServeUrl is { Length: > 0 })
                {
                    _ = await _sparks.EnvTailscaleServeDisableAsync();
                    notice = "Disabled Tailscale Serve";
                }
                else if (await _sparks.EnvTailscaleServeEnableAsync() is { } info)
                {
                    notice = $"Tailscale Serve active: {info.HttpsUrl}";
                }
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                hostStatus = _sparks.EnvHostStatus();
                Rebuild();
            });
            tsServeBtn.Content = NotesLook.Line(
                _sparks.State.TailscaleServeUrl is { Length: > 0 } ? "Disable Tailscale Serve" : "Enable Tailscale Serve",
                "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            hostBtns.Children.Add(tsServeBtn);

            var openWinBtn = NotesLook.Pill("flash.sparks.host.window", "Open Pairing Window", () =>
            {
                _ = _sparks.EnvPairWindowOpen();
                hostStatus = _sparks.EnvHostStatus();
                notice = "Pairing window open for 120 seconds";
                Rebuild();
            });
            openWinBtn.Content = NotesLook.Line("Open Pairing Window (120s)", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            hostBtns.Children.Add(openWinBtn);

            var genLinkBtn = NotesLook.Pill("flash.sparks.host.link", "Generate flash-link", () =>
            {
                generatedLink = _sparks.EnvPairFlashLink();
                hostStatus = _sparks.EnvHostStatus();
                if (generatedLink is not null)
                {
                    CopyConcealed(generatedLink.FlashLink);
                    notice = "Generated 5-min flash-link:// and copied transiently (skipped clipboard history)";
                }
                Rebuild();
            });
            genLinkBtn.Content = NotesLook.Line("Copy flash-link:// (5m)", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
            hostBtns.Children.Add(genLinkBtn);
            hostCard.Children.Add(hostBtns);

            if (generatedLink is not null)
            {
                hostCard.Children.Add(NotesLook.Line(generatedLink.FlashLink, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            }
            if (_sparks.LocalProjects.Count > 0)
            {
                hostCard.Children.Add(NotesLook.Line("Exposed Workspaces (Remote Access)", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
                foreach (var proj in _sparks.LocalProjects)
                {
                    var projToggle = new ToggleSwitch
                    {
                        Header = proj.Name,
                        OnContent = "Exposed",
                        OffContent = "Local only",
                        IsOn = proj.RemoteExposed,
                    };
                    var projId = proj.Id;
                    projToggle.Toggled += (_, _) =>
                    {
                        if (dialogClosed || _isClosing)
                        {
                            return;
                        }
                        var current = _sparks.State.Projects.FirstOrDefault(p => p.Id == projId);
                        if (current is not null && current.RemoteExposed != projToggle.IsOn)
                        {
                            _ = _sparks.UpdateProject(projId, remoteExposed: projToggle.IsOn);
                        }
                    };
                    hostCard.Children.Add(projToggle);
                }
            }
            body.Children.Add(WrapCard(hostCard));

            // Client Link Section
            var clientCard = new StackPanel { Spacing = FlashTokens.Space.S };
            clientCard.Children.Add(NotesLook.Line("Link Another Machine", "SettingsBodyMedium", FlashTokens.Font.Size.Body));
            var probeBtn = NotesLook.Pill("flash.sparks.ts.probe", "Probe Tailscale Peers", async () =>
            {
                tsStatus = await _sparks.EnvTailscaleProbeAsync();
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                Rebuild();
            });
            probeBtn.Content = NotesLook.Line("Probe Tailscale Peers", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            clientCard.Children.Add(probeBtn);

            if (tsStatus is { Running: true, Peers.Count: > 0 })
            {
                foreach (var peer in tsStatus.Peers)
                {
                    if (peer.SuggestedEndpoint(_sparks.State.Settings.RemoteTailscalePort) is { } ep)
                    {
                        var useBtn = NotesLook.Pill($"flash.sparks.ts.peer.{peer.Hostname}", peer.Hostname, () =>
                        {
                            endpointBox.Text = ep;
                            if (string.IsNullOrWhiteSpace(labelBox.Text))
                            {
                                labelBox.Text = peer.Hostname;
                            }
                        });
                        useBtn.Content = NotesLook.Line($"{peer.Hostname} ({peer.Os}) \u2014 Use", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
                        clientCard.Children.Add(useBtn);
                    }
                }
            }

            clientCard.Children.Add(endpointBox);
            clientCard.Children.Add(labelBox);
            var sasBtn = NotesLook.Pill("flash.sparks.pair.begin", "Start Visual SAS Pairing", async () =>
            {
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                var ep = endpointBox.Text.Trim();
                if (string.IsNullOrEmpty(ep))
                {
                    return;
                }
                if (ReplaceSasCts(createNew: true) is not { } ct)
                {
                    return;
                }
                var started = await _sparks.EnvPairBeginAsync(ep, string.IsNullOrWhiteSpace(labelBox.Text) ? null : labelBox.Text.Trim());
                if (dialogClosed || _isClosing || ct.IsCancellationRequested)
                {
                    return;
                }
                activeSas = started;
                Rebuild();
                if (started is not null)
                {
                    for (var i = 0; i < 125 && !ct.IsCancellationRequested && !dialogClosed && !_isClosing; i++)
                    {
                        try
                        {
                            await Task.Delay(1000, ct);
                        }
                        catch (OperationCanceledException)
                        {
                            return;
                        }
                        if (dialogClosed || _isClosing || ct.IsCancellationRequested)
                        {
                            return;
                        }
                        var poll = await _sparks.EnvPairPollAsync(started.PairId);
                        if (dialogClosed || _isClosing || ct.IsCancellationRequested)
                        {
                            return;
                        }
                        if (poll?.State == "approved")
                        {
                            activeSas = null;
                            notice = poll.Environment is { } env ? $"Paired with {env.Label}" : "Paired";
                            if (poll.Environment is { IsOutboundReachable: true } approvedEnv)
                            {
                                _ = SyncRemoteSessionsAsync(approvedEnv.Id);
                            }
                            Rebuild();
                            return;
                        }
                        if (poll?.State is "rejected" or "expired")
                        {
                            activeSas = null;
                            notice = $"Pairing {poll.State}";
                            Rebuild();
                            return;
                        }
                    }
                }
            });
            sasBtn.Content = NotesLook.Line("Pair with Visual Verification Code", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
            clientCard.Children.Add(sasBtn);

            if (activeSas is { } sas)
            {
                clientCard.Children.Add(NotesLook.Line(
                    $"Verify on {sas.HostName} ({sas.HostOs}): {sas.SasCode}",
                    "SettingsBodyMedium", FlashTokens.Font.Size.Heading2, "FlashAccentTextBrush"));
            }

            clientCard.Children.Add(linkBox);
            var pasteBtn = NotesLook.Pill("flash.sparks.pair.link", "Link via flash-link", async () =>
            {
                var uri = linkBox.Password.Trim();
                if (string.IsNullOrEmpty(uri))
                {
                    return;
                }
                linkBox.Password = string.Empty;
                var env = await _sparks.EnvPairLinkAsync(uri, string.IsNullOrWhiteSpace(labelBox.Text) ? null : labelBox.Text.Trim());
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                if (env is not null)
                {
                    notice = $"Linked {env.Label}";
                    _ = _metadataAttempted.Remove(env.Id);
                    _ = SyncRemoteSessionsAsync(env.Id);
                }
                Rebuild();
            });
            pasteBtn.Content = NotesLook.Line("Link via flash-link://", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
            clientCard.Children.Add(pasteBtn);
            body.Children.Add(WrapCard(clientCard));

            // Paired Machines
            var pairedHeader = NotesLook.Line($"Paired Machines ({_sparks.State.Environments.Count})", "SettingsBodyMedium", FlashTokens.Font.Size.Body);
            body.Children.Add(pairedHeader);
            foreach (var env in _sparks.State.Environments)
            {
                var card = new StackPanel { Spacing = FlashTokens.Space.Xs };
                var subtitle = env.IsOutboundReachable ? $"{env.Os} \u00B7 {env.EndpointUrl}" : $"{env.Os} \u00B7 Inbound client";
                card.Children.Add(NotesLook.Line($"{env.Label} ({env.Status})", "SettingsBodyMedium", FlashTokens.Font.Size.Body));
                card.Children.Add(NotesLook.Line($"{subtitle} \u00B7 FP: {env.FingerprintShort}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
                if (env.IsOutboundReachable && _remoteCaps.TryGetValue(env.Id, out var rCaps))
                {
                    var syncStatus = rCaps.ShareLocalSessions
                        ? $"T3 Connect: {rCaps.SharedThreadCount} shared session(s) across {rCaps.ExposedProjectCount} workspace(s)"
                        : "Remote session sharing disabled on this peer";
                    card.Children.Add(NotesLook.Line(
                        syncStatus,
                        "SettingsNote",
                        FlashTokens.Font.Size.SectionHeader,
                        rCaps.ShareLocalSessions ? "FlashStatusSuccessBrush" : "FlashTextTertiaryBrush"));
                }
                var shareToggle = new ToggleSwitch
                {
                    Header = "Share All Local Sessions (T3 Connect)",
                    OnContent = "Sharing local sessions",
                    OffContent = "Delegated threads only",
                    IsOn = env.ShareLocalSessions,
                };
                var envIdCopy = env.Id;
                var envLabelCopy = env.Label;
                shareToggle.Toggled += async (_, _) =>
                {
                    if (dialogClosed || _isClosing)
                    {
                        return;
                    }
                    var current = _sparks.EnvironmentOf(envIdCopy);
                    if (current is null || current.ShareLocalSessions == shareToggle.IsOn)
                    {
                        return;
                    }
                    var updated = await _sparks.EnvUpdateAsync(envIdCopy, shareLocalSessions: shareToggle.IsOn);
                    if (dialogClosed || _isClosing)
                    {
                        return;
                    }
                    if (updated is not null)
                    {
                        notice = updated.ShareLocalSessions
                            ? $"Sharing local sessions with {envLabelCopy}"
                            : $"Stopped sharing local sessions with {envLabelCopy}";
                    }
                    Rebuild();
                };
                card.Children.Add(shareToggle);

                var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
                if (env.IsOutboundReachable)
                {
                    var syncBtn = NotesLook.Pill($"flash.sparks.env.sync.{env.Id}", "Sync", async () =>
                    {
                        var syncRes = await _sparks.EnvSyncSessionsAsync(env.Id);
                        if (dialogClosed || _isClosing)
                        {
                            return;
                        }
                        if (syncRes is not null)
                        {
                            notice = syncRes.ShareLocalSessions
                                ? $"Synced {syncRes.SyncedThreads} session(s) from {env.Label}"
                                : $"Enable Share Local Sessions on {env.Label} to view its sessions";
                        }
                        _ = _metadataAttempted.Remove(env.Id);
                        await LoadRemoteMetadataAsync(env.Id, userInitiated: true);
                        if (!dialogClosed && !_isClosing)
                        {
                            Rebuild();
                        }
                    });
                    syncBtn.Content = NotesLook.Line("Sync Sessions", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush");
                    btns.Children.Add(syncBtn);

                    var pingBtn = NotesLook.Pill($"flash.sparks.env.ping.{env.Id}", "Ping", async () =>
                    {
                        var ping = await _sparks.EnvPingAsync(env.Id);
                        if (dialogClosed || _isClosing)
                        {
                            return;
                        }
                        if (ping is not null)
                        {
                            notice = ping.Ok ? $"{env.Label}: {ping.LatencyMs} ms" : $"{env.Label}: Offline";
                        }
                        Rebuild();
                    });
                    pingBtn.Content = NotesLook.Line("Ping", "SettingsNote", FlashTokens.Font.Size.SectionHeader);
                    btns.Children.Add(pingBtn);
                }
                var unlinkBtn = NotesLook.Pill($"flash.sparks.env.unlink.{env.Id}", "Unlink", async () =>
                {
                    if (ActiveThread?.EnvironmentId == env.Id)
                    {
                        SelectThread(null);
                    }
                    _ = await _sparks.EnvUnlinkAsync(env.Id);
                    _ = _remoteCaps.Remove(env.Id);
                    _ = _remoteProjects.Remove(env.Id);
                    _ = _metadataAttempted.Remove(env.Id);
                    if (_selectedEnvId == env.Id)
                    {
                        _selectedEnvId = "local";
                    }
                    if (dialogClosed || _isClosing)
                    {
                        return;
                    }
                    notice = $"Unlinked {env.Label}";
                    Rebuild();
                });
                unlinkBtn.Content = NotesLook.Line("Unlink & Revoke", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusDangerBrush");
                btns.Children.Add(unlinkBtn);
                card.Children.Add(btns);
                body.Children.Add(WrapCard(card));
            }
        }

        static string DialogStateKey(SparksState s) =>
            string.Join("|",
                s.RemoteHostRunning ? "1" : "0",
                s.TailscaleServeUrl ?? "",
                string.Join(",", s.PendingPairApprovals.Select(static p => p.PairId)),
                string.Join(",", s.Projects.Where(static p => p.IsLocalWorkspace).Select(static p => $"{p.Id}:{(p.RemoteExposed ? 1 : 0)}")),
                string.Join(",", s.Environments.Select(static e => $"{e.Id}:{e.Status}:{e.EndpointUrl}:{(e.ShareLocalSessions ? 1 : 0)}")));

        var lastDialogKey = DialogStateKey(_sparks.State);
        void OnDialogStateChanged(SparksState next) =>
            _ = DispatcherQueue.TryEnqueue(() =>
            {
                if (dialogClosed || _isClosing)
                {
                    return;
                }
                var nextKey = DialogStateKey(next);
                if (nextKey == lastDialogKey)
                {
                    return;
                }
                lastDialogKey = nextKey;
                Rebuild();
            });

        _sparks.StateChanged += OnDialogStateChanged;
        Rebuild();
        var dialog = new ContentDialog
        {
            XamlRoot = _root.XamlRoot,
            Title = "Remote Machines & Pairing",
            CloseButtonText = "Done",
            Content = new ScrollViewer { Content = body, MaxHeight = FlashTokens.Agents.WindowMinHeight },
        };
        try
        {
            _ = await dialog.ShowAsync();
        }
        finally
        {
            dialogClosed = true;
            _sparks.StateChanged -= OnDialogStateChanged;
            _ = ReplaceSasCts(createNew: false);
            linkBox.Password = string.Empty;
            generatedLink = null;
            Detach(endpointBox);
            Detach(labelBox);
            Detach(linkBox);
            body.Children.Clear();
            _dialogOpen = false;
            if (!_isClosing)
            {
                RenderAll();
            }
        }
    }

    private async Task OpenHandoffDialogAsync(SparksThread sourceThread)
    {
        if (_dialogOpen || _isClosing || _root.XamlRoot is null)
        {
            return;
        }
        var targets = _sparks.OutboundEnvironments;
        if (targets.Count == 0)
        {
            return;
        }
        _dialogOpen = true;
        var picker = new ComboBox
        {
            Header = "Target Machine",
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        foreach (var env in targets)
        {
            picker.Items.Add($"{env.Label} ({env.Os})");
        }
        picker.SelectedIndex = 0;
        var patchToggle = new ToggleSwitch { Header = "Transfer uncommitted git diff patch", IsOn = true };
        var promptBox = new TextBox
        {
            Header = "Optional Next Instruction",
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = FlashTokens.Agents.ComposerMinHeight,
        };
        var content = new StackPanel { Spacing = FlashTokens.Space.M };
        content.Children.Add(picker);
        content.Children.Add(patchToggle);
        content.Children.Add(promptBox);

        var dialog = new ContentDialog
        {
            XamlRoot = _root.XamlRoot,
            Title = "Hand Off Thread to Remote Machine",
            PrimaryButtonText = "Hand Off",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            Content = content,
        };
        ContentDialogResult dialogResult;
        try
        {
            dialogResult = await dialog.ShowAsync();
        }
        finally
        {
            _dialogOpen = false;
        }
        if (_isClosing || dialogResult != ContentDialogResult.Primary || picker.SelectedIndex < 0 || picker.SelectedIndex >= targets.Count)
        {
            return;
        }
        var target = targets[picker.SelectedIndex];
        var linked = _sparks.LinkedRemoteProjectId(sourceThread.ProjectId, target.Id);
        BeginBusy();
        RenderAll();
        SparksHandoffResult? res;
        try
        {
            res = await _sparks.ThreadHandoffAsync(
                sourceThread.Id,
                target.Id,
                remoteProjectId: linked,
                includePatch: patchToggle.IsOn,
                prompt: string.IsNullOrWhiteSpace(promptBox.Text) ? null : promptBox.Text.Trim());
        }
        finally
        {
            EndBusy();
        }
        if (_isClosing)
        {
            return;
        }
        if (res is not null)
        {
            SelectThread(res.TargetThread.Id);
        }
        else
        {
            RenderAll();
        }
    }

    private static void CopyConcealed(string secret)
    {
        var pkg = new DataPackage();
        pkg.SetText(secret);
        Clipboard.SetContentWithOptions(pkg, new ClipboardContentOptions
        {
            IsAllowedInHistory = false,
            IsRoamable = false,
        });
    }
}
