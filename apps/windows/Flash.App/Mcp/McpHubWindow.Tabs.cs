using System.Globalization;
using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.Mcp;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Mcp;

internal sealed partial class McpHubWindow
{
    private void RenderActiveTab()
    {
        _body.Children.Clear();
        switch (_activeTab)
        {
            case McpHubTab.Servers:
                RenderServersTab();
                break;
            case McpHubTab.Clients:
                RenderClientsTab();
                break;
            case McpHubTab.AccessControl:
                RenderAclTab();
                break;
            case McpHubTab.LiveWatch:
                RenderLiveWatchTab();
                break;
            case McpHubTab.Doctor:
                RenderDoctorTab();
                break;
            case McpHubTab.LocalTools:
                RenderLocalToolsTab();
                break;
            default:
                break;
        }
    }

    // 1. Upstream Servers tab.

    private void RenderServersTab()
    {
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        header.Children.Add(McpLook.ActionPill("flash.mcp.servers.add", Symbol.Add, _showServerForm ? "Hide Server Form" : "Add MCP Server", () =>
        {
            _showServerForm = !_showServerForm;
            if (_showServerForm && _srvName.Length == 0)
            {
                ResetServerForm();
            }
            RenderAll();
        }, primary: !_showServerForm));
        header.Children.Add(McpLook.ActionPill("flash.mcp.servers.refresh", Symbol.Refresh, "Refresh Servers", () => _ = _mcp.Refresh()));
        _body.Children.Add(header);

        if (_showServerForm)
        {
            _body.Children.Add(BuildServerForm());
        }

        var servers = _mcp.Current.Servers;
        if (servers.Count == 0)
        {
            _body.Children.Add(McpLook.Card(McpLook.Wrapped(
                "No upstream MCP servers configured yet. Add a stdio or HTTP server above, or enable the built-in Flash Local MCP Server.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
        }
        else
        {
            foreach (var srv in servers)
            {
                _body.Children.Add(BuildServerCard(srv));
            }
        }

        if (_lastProbe is { } probe)
        {
            _body.Children.Add(BuildProbeCard(probe));
        }
    }

    private Border BuildServerForm()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        stack.Children.Add(NotesLook.Line("Configure Upstream MCP Server", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));

        var nameField = Field(_srvName, "github", "flash.mcp.form.name");
        nameField.TextChanged += (_, _) => _srvName = nameField.Text;
        stack.Children.Add(McpLook.LabeledField("Server Name (letters, digits, - or _)", nameField));

        var transportChoices = Choices("mcpTransport",
            new[] { (McpValues.TransportStdio, "Stdio Command"), (McpValues.TransportHttp, "HTTP Endpoint") },
            _srvTransport,
            picked =>
            {
                _srvTransport = picked;
                RenderAll();
            }, "flash.mcp.form.transport");
        stack.Children.Add(transportChoices);

        var isHttp = _srvTransport == McpValues.TransportHttp;
        var targetField = Field(_srvTarget, isHttp ? "https://mcp.example.com/mcp" : "npx", "flash.mcp.form.target");
        targetField.TextChanged += (_, _) => _srvTarget = targetField.Text;
        stack.Children.Add(McpLook.LabeledField(isHttp ? "Endpoint URL" : "Executable Command", targetField));

        if (!isHttp)
        {
            var argsField = Field(_srvArgs, "-y @modelcontextprotocol/server-github", "flash.mcp.form.args");
            argsField.TextChanged += (_, _) => _srvArgs = argsField.Text;
            stack.Children.Add(McpLook.LabeledField("Arguments (space-separated)", argsField));
        }

        var secretField = McpLook.MultilineField(
            "flash.mcp.form.secrets",
            _srvSecrets,
            isHttp ? "Authorization: Bearer ...\n(optional, saved to config and cleared from form)" : "GITHUB_TOKEN=...\n(optional KEY=VALUE lines, cleared from form)");
        secretField.TextChanged += (_, _) => _srvSecrets = secretField.Text;
        stack.Children.Add(McpLook.LabeledField(isHttp ? "HTTP Headers (Key: Value per line)" : "Environment Variables (KEY=VALUE per line)", secretField));

        var tagsField = Field(_srvTags, "vcs, dev", "flash.mcp.form.tags");
        tagsField.TextChanged += (_, _) => _srvTags = tagsField.Text;
        var cpmField = Field(_srvCpm, "60 (optional)", "flash.mcp.form.cpm");
        cpmField.TextChanged += (_, _) => _srvCpm = cpmField.Text;
        stack.Children.Add(Buttons(McpLook.LabeledField("Tags", tagsField), McpLook.LabeledField("Calls / min limit", cpmField)));

        stack.Children.Add(Buttons(
            McpLook.ActionPill("flash.mcp.form.save", Symbol.Save, "Save Server", SaveServerFromForm, primary: true),
            McpLook.ActionPill("flash.mcp.form.cancel", Symbol.Cancel, "Cancel Edit", () =>
            {
                ResetServerForm();
                _showServerForm = false;
                RenderAll();
            })));
        return McpLook.Card(stack);
    }

    private void SaveServerFromForm()
    {
        var isHttp = _srvTransport == McpValues.TransportHttp;
        var env = !isHttp && _srvSecrets.Trim().Length > 0 ? McpValues.ParseKeyValues(_srvSecrets, '=') : null;
        var headers = isHttp && _srvSecrets.Trim().Length > 0 ? McpValues.ParseKeyValues(_srvSecrets, ':') : null;
        uint? cpm = uint.TryParse(_srvCpm.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out var parsedCpm) && parsedCpm >= 1
            ? parsedCpm
            : null;
        var input = new McpServerSaveInput
        {
            Name = _srvName.Trim(),
            TransportType = _srvTransport,
            Command = isHttp ? "" : _srvTarget.Trim(),
            Args = isHttp ? [] : McpValues.SplitArgs(_srvArgs),
            Env = env,
            Url = isHttp ? _srvTarget.Trim() : "",
            Headers = headers,
            Tags = McpValues.SplitList(_srvTags),
            CallsPerMinute = cpm,
        };
        if (_mcp.SaveServer(input) is not null)
        {
            ResetServerForm();
            _showServerForm = false;
        }
        RenderAll();
    }

    private void ResetServerForm()
    {
        _srvName = "";
        _srvTransport = McpValues.TransportStdio;
        _srvTarget = "";
        _srvArgs = "";
        _srvSecrets = "";
        _srvTags = "";
        _srvCpm = "";
    }

    private Border BuildServerCard(McpServerSummary srv)
    {
        var drifts = _mcp.Current.Drifts.TryGetValue(srv.Name, out var list) ? list : [];
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };

        var titleRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        titleRow.Children.Add(NotesLook.Line(srv.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"));
        titleRow.Children.Add(McpLook.Badge(srv.TransportType.ToUpperInvariant(), McpLook.BadgeTone.Neutral));
        titleRow.Children.Add(McpLook.Badge(srv.Enabled ? "Enabled" : "Disabled", srv.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        if (drifts.Count > 0)
        {
            titleRow.Children.Add(McpLook.Badge($"Drift ({drifts.Count})", McpLook.BadgeTone.Warning));
        }
        stack.Children.Add(titleRow);

        var targetLine = srv.Args.Count > 0 ? $"{srv.Target} {string.Join(' ', srv.Args)}" : srv.Target;
        stack.Children.Add(McpLook.MonoBox(targetLine));

        var metaParts = new List<string>();
        if (srv.EnvKeys.Count > 0)
        {
            metaParts.Add($"Env keys: {string.Join(", ", srv.EnvKeys)}");
        }
        if (srv.HeaderKeys.Count > 0)
        {
            metaParts.Add($"Header keys: {string.Join(", ", srv.HeaderKeys)}");
        }
        if (srv.CallsPerMinute is { } limit)
        {
            metaParts.Add($"Rate limit: {limit}/min");
        }
        if (srv.Tags.Count > 0)
        {
            metaParts.Add($"Tags: {string.Join(", ", srv.Tags)}");
        }
        if (metaParts.Count > 0)
        {
            stack.Children.Add(McpLook.Wrapped(string.Join(" · ", metaParts), "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.toggle.{srv.Name}", Symbol.SwitchApps, srv.Enabled ? "Disable Server" : "Enable Server", () =>
        {
            _ = _mcp.ToggleServer(srv.Name, !srv.Enabled);
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.probe.{srv.Name}", Symbol.Find, _isProbing ? "Probing…" : "Probe Tools", () => _ = ProbeServerAsync(srv.Name)));
        if (drifts.Count > 0)
        {
            actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.pin.{srv.Name}", Symbol.Accept, "Accept Pin", () =>
            {
                _ = _mcp.AcceptPin(srv.Name);
                RenderAll();
            }, primary: true));
        }
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.edit.{srv.Name}", Symbol.Edit, "Edit Server", () =>
        {
            _srvName = srv.Name;
            _srvTransport = srv.TransportType;
            _srvTarget = srv.Target;
            _srvArgs = string.Join(' ', srv.Args);
            _srvSecrets = "";
            _srvTags = string.Join(", ", srv.Tags);
            _srvCpm = srv.CallsPerMinute?.ToString(CultureInfo.InvariantCulture) ?? "";
            _showServerForm = true;
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.delete.{srv.Name}", Symbol.Delete, "Delete Server", () =>
        {
            _ = _mcp.DeleteServer(srv.Name);
            if (_lastProbe?.Server == srv.Name)
            {
                _lastProbe = null;
            }
            RenderAll();
        }));
        stack.Children.Add(actions);
        return McpLook.Card(stack);
    }

    private async Task ProbeServerAsync(string name)
    {
        if (_isProbing)
        {
            return;
        }
        _isProbing = true;
        RenderAll();
        try
        {
            _lastProbe = await _mcp.ProbeServerAsync(name).ConfigureAwait(true);
        }
        finally
        {
            _isProbing = false;
            if (!_isClosing)
            {
                RenderAll();
            }
        }
    }

    private Border BuildProbeCard(McpServerProbeResult probe)
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(NotesLook.Line($"Probe Result: {probe.Server} ({probe.Tools.Count} tools)", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
        if (probe.Drift.Count > 0)
        {
            stack.Children.Add(McpLook.Badge($"Pin drift detected: {string.Join(", ", probe.Drift)}", McpLook.BadgeTone.Warning));
        }
        foreach (var tool in probe.Tools.Take(25))
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            row.Children.Add(NotesLook.Line(tool.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            row.Children.Add(McpLook.Badge(tool.IsMutating ? "Write" : "Read", tool.IsMutating ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Neutral));
            stack.Children.Add(row);
        }
        return McpLook.Card(stack);
    }

    // 2. Client Sync tab.

    private void RenderClientsTab()
    {
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.preview", Symbol.Preview, "Preview All Sync", () =>
        {
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.apply", Symbol.Sync, "Sync Detected Clients", () =>
        {
            _syncOutcomes = _mcp.ApplyClientSync();
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }, primary: true));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.eject", Symbol.DisconnectDrive, "Eject Managed Entries", () =>
        {
            _syncOutcomes = _mcp.EjectClients();
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }));
        _body.Children.Add(actions);

        var clients = _mcp.Current.Clients;
        var previewMap = _syncPreviews.ToDictionary(p => p.Id, StringComparer.Ordinal);
        foreach (var client in clients)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            row.Children.Add(NotesLook.Line(client.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"));
            row.Children.Add(McpLook.Badge(client.Detected ? "Detected" : "Not Detected", client.Detected ? McpLook.BadgeTone.Accent : McpLook.BadgeTone.Neutral));
            if (client.Synced)
            {
                row.Children.Add(McpLook.Badge($"Synced ({client.ManagedServers.Count})", McpLook.BadgeTone.Success));
            }
            if (client.MaxTools is { } cap)
            {
                row.Children.Add(McpLook.Badge($"Cap: {cap} tools", McpLook.BadgeTone.Neutral));
            }
            stack.Children.Add(row);
            stack.Children.Add(McpLook.Wrapped(client.ConfigPath, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));

            if (previewMap.TryGetValue(client.Id, out var preview))
            {
                var diffLine = $"Add: {preview.Add.Count} · Update: {preview.Update.Count} · Remove: {preview.Remove.Count} · Foreign preserved: {preview.ForeignPreserved.Count}";
                stack.Children.Add(McpLook.Wrapped(diffLine, "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
                foreach (var warn in preview.Warnings)
                {
                    stack.Children.Add(McpLook.Badge(warn, McpLook.BadgeTone.Warning));
                }
            }

            var clientButtons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            clientButtons.Children.Add(McpLook.ActionPill($"flash.mcp.client.sync.{client.Id}", Symbol.Sync, "Sync Client", () =>
            {
                _syncOutcomes = _mcp.ApplyClientSync(new[] { client.Id });
                _syncPreviews = _mcp.PreviewClientSync();
                RenderAll();
            }));
            if (client.Synced)
            {
                clientButtons.Children.Add(McpLook.ActionPill($"flash.mcp.client.eject.{client.Id}", Symbol.DisconnectDrive, "Eject Client", () =>
                {
                    _syncOutcomes = _mcp.EjectClients(new[] { client.Id });
                    _syncPreviews = _mcp.PreviewClientSync();
                    RenderAll();
                }));
            }
            stack.Children.Add(clientButtons);
            _body.Children.Add(McpLook.Card(stack));
        }

        if (_syncOutcomes.Count > 0)
        {
            var summary = new StackPanel { Spacing = FlashTokens.Space.Xs };
            summary.Children.Add(NotesLook.Line("Last Sync Result", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
            foreach (var o in _syncOutcomes)
            {
                var line = o.Ok
                    ? $"{o.Id}: +{o.Added} / ~{o.Updated} / -{o.Removed}" + (o.BackupPath is not null ? " (backup saved)" : "")
                    : $"{o.Id}: failed — {o.Error ?? "unknown error"}";
                summary.Children.Add(McpLook.Badge(line, o.Ok ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Danger));
            }
            _body.Children.Add(McpLook.Card(summary));
        }
    }

    // 3. Access Control tab.

    private void LoadAclDrafts()
    {
        _acl = _mcp.GetAcl();
        var clientIds = _mcp.Current.Clients.Select(c => c.Id).Append("flash-ai").Distinct(StringComparer.Ordinal).ToList();
        if (_aclSelectedClient.Length == 0 || !clientIds.Contains(_aclSelectedClient))
        {
            _aclSelectedClient = clientIds.FirstOrDefault() ?? "flash-ai";
        }
        LoadClientAclDraft(_aclSelectedClient);

        var serverNames = _mcp.Current.Servers.Select(s => s.Name).ToList();
        if (_aclSelectedServer.Length == 0 || !serverNames.Contains(_aclSelectedServer))
        {
            _aclSelectedServer = serverNames.FirstOrDefault() ?? "";
        }
        LoadServerAclDraft(_aclSelectedServer);
    }

    private void LoadClientAclDraft(string clientId)
    {
        var rule = _acl.Clients.TryGetValue(clientId, out var existing) ? existing : new McpClientRule();
        _aclClientServers = string.Join(", ", rule.Servers);
        _aclClientMaxTools = rule.MaxTools?.ToString(CultureInfo.InvariantCulture) ?? "";
        _aclClientAllow = string.Join(", ", rule.Tools.Allow);
        _aclClientDeny = string.Join(", ", rule.Tools.Deny);
        _aclClientDrift = string.IsNullOrWhiteSpace(rule.Tools.Drift) ? McpValues.DriftWarn : rule.Tools.Drift;
    }

    private void LoadServerAclDraft(string serverName)
    {
        var rules = serverName.Length > 0 && _acl.Servers.TryGetValue(serverName, out var existing) ? existing : new McpToolRules();
        _aclServerAllow = string.Join(", ", rules.Allow);
        _aclServerDeny = string.Join(", ", rules.Deny);
        _aclServerDrift = string.IsNullOrWhiteSpace(rules.Drift) ? McpValues.DriftWarn : rules.Drift;
    }

    private void RenderAclTab()
    {
        // Per-client ACL card.
        var clientIds = _mcp.Current.Clients.Select(c => c.Id).Append("flash-ai").Distinct(StringComparer.Ordinal).ToList();
        var clientCard = new StackPanel { Spacing = FlashTokens.Space.S };
        clientCard.Children.Add(NotesLook.Line("Per-Client Routing & Tool Rules", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
        var pickerRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        foreach (var cid in clientIds)
        {
            var chosen = cid == _aclSelectedClient;
            var pill = NotesLook.Pill($"flash.mcp.acl.client.{cid}", cid, () =>
            {
                _aclSelectedClient = cid;
                LoadClientAclDraft(cid);
                RenderAll();
            });
            pill.Content = NotesLook.Line(cid, chosen ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.SectionHeader,
                chosen ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(pill, chosen, "FlashBgElevatedBrush");
            pickerRow.Children.Add(pill);
        }
        clientCard.Children.Add(new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = pickerRow });

        var serversBox = Field(_aclClientServers, "Leave empty for all enabled servers (e.g. flash, github)", "flash.mcp.acl.client-servers");
        serversBox.TextChanged += (_, _) => _aclClientServers = serversBox.Text;
        var capBox = Field(_aclClientMaxTools, "Optional max tools cap (e.g. 40)", "flash.mcp.acl.client-max");
        capBox.TextChanged += (_, _) => _aclClientMaxTools = capBox.Text;
        var allowBox = Field(_aclClientAllow, "Glob allow patterns (e.g. read_*, list_*)", "flash.mcp.acl.client-allow");
        allowBox.TextChanged += (_, _) => _aclClientAllow = allowBox.Text;
        var denyBox = Field(_aclClientDeny, "Glob deny patterns (e.g. delete_*, drop_*)", "flash.mcp.acl.client-deny");
        denyBox.TextChanged += (_, _) => _aclClientDeny = denyBox.Text;

        clientCard.Children.Add(McpLook.LabeledField("Allowed Servers", serversBox));
        clientCard.Children.Add(McpLook.LabeledField("Max Tools", capBox));
        clientCard.Children.Add(McpLook.LabeledField("Tool Allow Patterns", allowBox));
        clientCard.Children.Add(McpLook.LabeledField("Tool Deny Patterns", denyBox));
        clientCard.Children.Add(Choices("aclClientDrift", McpValues.DriftPolicies, _aclClientDrift, v => _aclClientDrift = v, "flash.mcp.acl.client-drift"));
        clientCard.Children.Add(McpLook.ActionPill("flash.mcp.acl.save-client", Symbol.Save, $"Save Rules for {_aclSelectedClient}", () =>
        {
            int? maxTools = int.TryParse(_aclClientMaxTools.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out var parsed) && parsed > 0 ? parsed : null;
            var updated = new Dictionary<string, McpClientRule>(_acl.Clients, StringComparer.Ordinal)
            {
                [_aclSelectedClient] = new McpClientRule
                {
                    Servers = McpValues.SplitList(_aclClientServers),
                    MaxTools = maxTools,
                    Tools = new McpToolRules
                    {
                        Allow = McpValues.SplitList(_aclClientAllow),
                        Deny = McpValues.SplitList(_aclClientDeny),
                        Drift = _aclClientDrift,
                    },
                },
            };
            if (_mcp.SaveAcl(updated, null))
            {
                LoadAclDrafts();
            }
            RenderAll();
        }, primary: true));
        _body.Children.Add(McpLook.Card(clientCard));

        // Per-server ACL card.
        var serverCard = new StackPanel { Spacing = FlashTokens.Space.S };
        serverCard.Children.Add(NotesLook.Line("Per-Server Tool Rules", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
        if (_mcp.Current.Servers.Count == 0)
        {
            serverCard.Children.Add(McpLook.Wrapped("Add an upstream server to edit per-server tool allow/deny lists.", "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
        }
        else
        {
            var srvRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            foreach (var srv in _mcp.Current.Servers)
            {
                var chosen = srv.Name == _aclSelectedServer;
                var pill = NotesLook.Pill($"flash.mcp.acl.srv.{srv.Name}", srv.Name, () =>
                {
                    _aclSelectedServer = srv.Name;
                    LoadServerAclDraft(srv.Name);
                    RenderAll();
                });
                pill.Content = NotesLook.Line(srv.Name, chosen ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.SectionHeader,
                    chosen ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
                NotesLook.Paint(pill, chosen, "FlashBgElevatedBrush");
                srvRow.Children.Add(pill);
            }
            serverCard.Children.Add(srvRow);

            var srvAllow = Field(_aclServerAllow, "Glob allow patterns (empty = all)", "flash.mcp.acl.srv-allow");
            srvAllow.TextChanged += (_, _) => _aclServerAllow = srvAllow.Text;
            var srvDeny = Field(_aclServerDeny, "Glob deny patterns (always wins)", "flash.mcp.acl.srv-deny");
            srvDeny.TextChanged += (_, _) => _aclServerDeny = srvDeny.Text;
            serverCard.Children.Add(McpLook.LabeledField("Tool Allow Patterns", srvAllow));
            serverCard.Children.Add(McpLook.LabeledField("Tool Deny Patterns", srvDeny));
            serverCard.Children.Add(Choices("aclServerDrift", McpValues.DriftPolicies, _aclServerDrift, v => _aclServerDrift = v, "flash.mcp.acl.srv-drift"));
            serverCard.Children.Add(McpLook.ActionPill("flash.mcp.acl.save-server", Symbol.Save, $"Save Rules for {_aclSelectedServer}", () =>
            {
                var updated = new Dictionary<string, McpToolRules>(_acl.Servers, StringComparer.Ordinal)
                {
                    [_aclSelectedServer] = new McpToolRules
                    {
                        Allow = McpValues.SplitList(_aclServerAllow),
                        Deny = McpValues.SplitList(_aclServerDeny),
                        Drift = _aclServerDrift,
                    },
                };
                if (_mcp.SaveAcl(null, updated))
                {
                    LoadAclDrafts();
                }
                RenderAll();
            }, primary: true));
        }
        _body.Children.Add(McpLook.Card(serverCard));
    }

    // 4. Live Watch tab.

    private void RenderLiveWatchTab()
    {
        var filterRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        var srvFilter = Field(_watchServer, "Server filter", "flash.mcp.watch.server");
        srvFilter.TextChanged += (_, _) => _watchServer = srvFilter.Text;
        var cliFilter = Field(_watchClient, "Client filter", "flash.mcp.watch.client");
        cliFilter.TextChanged += (_, _) => _watchClient = cliFilter.Text;
        var kindFilter = Field(_watchKind, "Kind (call, denied…)", "flash.mcp.watch.kind");
        kindFilter.TextChanged += (_, _) => _watchKind = kindFilter.Text;
        filterRow.Children.Add(srvFilter);
        filterRow.Children.Add(cliFilter);
        filterRow.Children.Add(kindFilter);
        filterRow.Children.Add(McpLook.ActionPill("flash.mcp.watch.refresh", Symbol.Refresh, "Refresh Watch", () =>
        {
            _watchEvents = _mcp.RecentWatch(100, _watchServer, _watchClient, _watchKind);
            RenderAll();
        }));
        _body.Children.Add(filterRow);

        var statusRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        statusRow.Children.Add(McpLook.Badge(_mcp.IsWatchActive ? "Live Tail Active" : "Tail Paused", _mcp.IsWatchActive ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        statusRow.Children.Add(McpLook.Badge($"Capture: {_mcp.Current.CaptureMode}", _mcp.Current.CaptureMode == McpValues.CaptureRedacted ? McpLook.BadgeTone.Accent : McpLook.BadgeTone.Warning));
        _body.Children.Add(statusRow);

        if (_watchEvents.Count == 0)
        {
            _body.Children.Add(McpLook.Card(McpLook.Wrapped(
                "No redacted MCP traffic events recorded yet today. Tool calls through the gateway or Flash AI @mcp appear here automatically while Live Watch is open.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
            return;
        }

        foreach (var ev in _watchEvents)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            var tone = ev.Kind is "denied" or "throttled" || !ev.Ok
                ? McpLook.BadgeTone.Danger
                : ev.Kind == "drift" ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success;
            top.Children.Add(McpLook.Badge(ev.Kind, tone));
            top.Children.Add(NotesLook.Line(ev.Tool is not null ? $"{ev.Server}/{ev.Tool}" : ev.Server, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            if (!string.IsNullOrEmpty(ev.Client))
            {
                top.Children.Add(McpLook.Badge(ev.Client, McpLook.BadgeTone.Neutral));
            }
            top.Children.Add(NotesLook.Line($"{ev.DurationMs} ms · {ev.Timestamp}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            stack.Children.Add(top);
            if (!string.IsNullOrEmpty(ev.Error))
            {
                stack.Children.Add(McpLook.Wrapped(ev.Error, "SettingsError", FlashTokens.Font.Size.SectionHeader, "FlashBadgeDangerFgBrush"));
            }
            if (!string.IsNullOrEmpty(ev.Args))
            {
                stack.Children.Add(McpLook.MonoBox(ev.Args));
            }
            _body.Children.Add(McpLook.Card(stack));
        }
    }

    // 5. Doctor tab.

    private void RenderDoctorTab()
    {
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        actions.Children.Add(McpLook.ActionPill("flash.mcp.doctor.static", Symbol.Repair, _isRunningDoctor ? "Checking…" : "Run Static Check", () => _ = RunDoctorAsync(probe: false), primary: true));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.doctor.probe", Symbol.Sync, _isRunningDoctor ? "Probing…" : "Run Live Probe", () => _ = RunDoctorAsync(probe: true)));
        _body.Children.Add(actions);

        if (_doctorReport is null)
        {
            _body.Children.Add(McpLook.Card(McpLook.Wrapped("Run Doctor to check config syntax, stdio binaries, token permissions, client sync drift, and tool pins.", "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
            return;
        }

        var sumRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        sumRow.Children.Add(McpLook.Badge($"{_doctorReport.Summary.Ok} OK", McpLook.BadgeTone.Success));
        sumRow.Children.Add(McpLook.Badge($"{_doctorReport.Summary.Warn} Warnings", _doctorReport.Summary.Warn > 0 ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Neutral));
        sumRow.Children.Add(McpLook.Badge($"{_doctorReport.Summary.Error} Errors", _doctorReport.Summary.Error > 0 ? McpLook.BadgeTone.Danger : McpLook.BadgeTone.Neutral));
        _body.Children.Add(sumRow);

        foreach (var check in _doctorReport.Checks)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            var tone = check.Severity switch
            {
                McpValues.SeverityError => McpLook.BadgeTone.Danger,
                McpValues.SeverityWarn => McpLook.BadgeTone.Warning,
                _ => McpLook.BadgeTone.Success,
            };
            head.Children.Add(McpLook.Badge(check.Severity.ToUpperInvariant(), tone));
            head.Children.Add(McpLook.Badge(check.Category, McpLook.BadgeTone.Neutral));
            head.Children.Add(NotesLook.Line(check.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            stack.Children.Add(head);
            stack.Children.Add(McpLook.Wrapped(check.Detail, "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
            if (!string.IsNullOrWhiteSpace(check.FixHint))
            {
                stack.Children.Add(McpLook.Wrapped($"Fix: {check.FixHint}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashAccentTextBrush"));
            }
            _body.Children.Add(McpLook.Card(stack));
        }
    }

    private async Task RunDoctorAsync(bool probe)
    {
        if (_isRunningDoctor)
        {
            return;
        }
        _isRunningDoctor = true;
        RenderAll();
        try
        {
            _doctorReport = await _mcp.RunDoctorAsync(probe).ConfigureAwait(true);
        }
        finally
        {
            _isRunningDoctor = false;
            if (!_isClosing)
            {
                RenderAll();
            }
        }
    }

    // 6. Local Tools tab.

    private void RenderLocalToolsTab()
    {
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        head.Children.Add(McpLook.Badge(_localTools.Enabled ? "Local Server Enabled" : "Local Server Disabled", _localTools.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        head.Children.Add(McpLook.Badge(_localTools.WriteEnabled ? "Write Tools Allowed" : "Read-Only Mode", _localTools.WriteEnabled ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Accent));
        head.Children.Add(McpLook.ActionPill("flash.mcp.local.refresh", Symbol.Refresh, "Refresh Local Tools", () =>
        {
            _localTools = _mcp.ListLocalTools();
            RenderAll();
        }));
        _body.Children.Add(head);

        if (_localTools.Tools.Count == 0)
        {
            _body.Children.Add(McpLook.Card(McpLook.Wrapped(
                "No Flash Local MCP Server tools are currently exposed. Enable the local server in Settings › MCP Hub.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
            return;
        }

        foreach (var tool in _localTools.Tools)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            row.Children.Add(NotesLook.Line(tool.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            row.Children.Add(McpLook.Badge(tool.IsMutating ? "Mutating Write" : "Read-Only", tool.IsMutating ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success));
            stack.Children.Add(row);
            if (!string.IsNullOrWhiteSpace(tool.Description))
            {
                stack.Children.Add(McpLook.Wrapped(tool.Description, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            }
            _body.Children.Add(McpLook.Card(stack));
        }
    }
}
