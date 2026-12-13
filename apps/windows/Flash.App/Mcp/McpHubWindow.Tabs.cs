using System.Globalization;
using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Mcp;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Mcp;

internal sealed partial class McpHubWindow
{
    private void RenderActiveTab()
    {
        if (_activeTab is McpHubTab.Servers or McpHubTab.LocalTools)
        {
            if (_activeTab == McpHubTab.LocalTools)
            {
                _selectedServer = LocalServerSelection;
                _showServerForm = false;
            }
            _contentHost.Content = BuildServersMasterDetail();
            return;
        }

        _body.Children.Clear();
        switch (_activeTab)
        {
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
            default:
                break;
        }
        _contentHost.Content = _bodyScroll;
    }

    // 1. Servers Master-Detail Split View.

    private Grid BuildServersMasterDetail()
    {
        var split = new Grid();
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Mcp.ServerListWidth) });
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        split.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var leftPane = BuildServerListPane();
        var divider = NotesLook.Hairline(isVertical: true);
        var rightPane = BuildServerInspectorPane();

        Grid.SetColumn(leftPane, 0);
        Grid.SetColumn(divider, 1);
        Grid.SetColumn(rightPane, 2);
        split.Children.Add(leftPane);
        split.Children.Add(divider);
        split.Children.Add(rightPane);
        return split;
    }

    private Grid BuildServerListPane()
    {
        var pane = new Grid
        {
            Background = NotesLook.Brush("FlashBgSidebarBrush"),
            Padding = new Thickness(FlashTokens.Space.S),
            RowSpacing = FlashTokens.Space.S,
        };
        pane.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        pane.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

        var header = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.Children.Add(NotesLook.Line("Servers", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"));
        var addBtn = McpLook.ActionPill("flash.mcp.servers.add", Symbol.Add, "Add", () =>
        {
            ResetServerForm();
            _showServerForm = true;
            RenderAll();
        }, primary: true);
        Grid.SetColumn(addBtn, 1);
        header.Children.Add(addBtn);

        var list = new StackPanel { Spacing = FlashTokens.Space.Xs };
        list.Children.Add(BuildServerListRow(
            id: LocalServerSelection,
            name: "Flash Local MCP",
            subtitle: $"LOCAL · {_localTools.Tools.Count} tools",
            tone: _localTools.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral,
            hasDrift: false));

        var servers = _mcp.Current.Servers;
        if (servers.Count > 0)
        {
            var sep = NotesLook.Line("UPSTREAM SERVERS", "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
            sep.Margin = new Thickness(FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.Xs);
            list.Children.Add(sep);
            foreach (var srv in servers)
            {
                var hasDrift = _mcp.Current.Drifts.TryGetValue(srv.Name, out var d) && d.Count > 0;
                var toolHint = _probes.TryGetValue(srv.Name, out var probed) ? $" · {probed.Tools.Count} tools" : "";
                list.Children.Add(BuildServerListRow(
                    id: srv.Name,
                    name: srv.Name,
                    subtitle: $"{srv.TransportType.ToUpperInvariant()}{toolHint}",
                    tone: srv.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral,
                    hasDrift: hasDrift));
            }
        }

        var scroller = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = list,
        };
        Grid.SetRow(header, 0);
        Grid.SetRow(scroller, 1);
        pane.Children.Add(header);
        pane.Children.Add(scroller);
        return pane;
    }

    private Border BuildServerListRow(string id, string name, string subtitle, McpLook.BadgeTone tone, bool hasDrift)
    {
        var selected = !_showServerForm && string.Equals(_selectedServer, id, StringComparison.Ordinal);
        var restingBg = NotesLook.Brush(selected ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush");
        var hoverBg = NotesLook.Brush("FlashFillHoverBrush");

        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var dot = McpLook.StatusDot(tone);
        Grid.SetColumn(dot, 0);
        grid.Children.Add(dot);

        var textStack = new StackPanel { Spacing = 0 };
        textStack.Children.Add(NotesLook.Line(name, selected ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
        textStack.Children.Add(NotesLook.Line(subtitle, "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        Grid.SetColumn(textStack, 1);
        grid.Children.Add(textStack);

        if (hasDrift)
        {
            var driftDot = McpLook.StatusDot(McpLook.BadgeTone.Warning);
            Grid.SetColumn(driftDot, 2);
            grid.Children.Add(driftDot);
        }

        var btn = new Button
        {
            Style = StyleOf("FooterButtonStyle"),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = grid,
        };
        btn.Click += (_, _) =>
        {
            _selectedServer = id;
            _showServerForm = false;
            RenderAll();
        };

        var row = new Border
        {
            Background = restingBg,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = btn,
        };
        row.PointerEntered += (_, _) =>
        {
            if (!selected)
            {
                row.Background = hoverBg;
            }
        };
        row.PointerExited += (_, _) => row.Background = restingBg;
        return row;
    }

    private ScrollViewer BuildServerInspectorPane()
    {
        var stack = new StackPanel { Spacing = FlashTokens.Space.M };
        if (_showServerForm)
        {
            stack.Children.Add(BuildServerForm());
        }
        else if (_selectedServer == LocalServerSelection)
        {
            BuildLocalServerInspector(stack);
        }
        else if (_mcp.Current.Servers.FirstOrDefault(s => string.Equals(s.Name, _selectedServer, StringComparison.Ordinal)) is { } srv)
        {
            BuildUpstreamServerInspector(stack, srv);
        }
        else
        {
            _selectedServer = LocalServerSelection;
            BuildLocalServerInspector(stack);
        }

        return new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Padding = new Thickness(FlashTokens.Mcp.InspectorPadding),
            Content = stack,
        };
    }

    private void BuildLocalServerInspector(StackPanel stack)
    {
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        header.Children.Add(NotesLook.Line("Flash Local MCP Server", "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush"));
        header.Children.Add(McpLook.Badge(_localTools.Enabled ? "Enabled" : "Disabled", _localTools.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        header.Children.Add(McpLook.Badge(_localTools.WriteEnabled ? "Write Allowed" : "Read-Only", _localTools.WriteEnabled ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Accent));
        stack.Children.Add(header);

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        actions.Children.Add(McpLook.ActionPill("flash.mcp.local.refresh", Symbol.Refresh, "Refresh Tools", () =>
        {
            _localTools = _mcp.ListLocalTools();
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.local.settings", Symbol.Setting, "Configure in Settings", _openSettings));
        stack.Children.Add(actions);

        if (_localTools.Tools.Count == 0)
        {
            stack.Children.Add(McpLook.Card(McpLook.Wrapped(
                "No Flash Local MCP Server tools are currently exposed. Enable the local server in Settings › MCP Hub.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
            return;
        }

        var toolList = new StackPanel { Spacing = FlashTokens.Space.S };
        foreach (var tool in _localTools.Tools)
        {
            var item = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            var nameBlock = NotesLook.Line(tool.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
            nameBlock.FontFamily = NotesLook.Mono;
            row.Children.Add(nameBlock);
            row.Children.Add(McpLook.Badge(tool.IsMutating ? "Write" : "Read", tool.IsMutating ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success));
            item.Children.Add(row);
            if (!string.IsNullOrWhiteSpace(tool.Description))
            {
                item.Children.Add(McpLook.Wrapped(tool.Description, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            }
            toolList.Children.Add(McpLook.Card(item));
        }
        stack.Children.Add(toolList);
    }

    private void BuildUpstreamServerInspector(StackPanel stack, McpServerSummary srv)
    {
        var drifts = _mcp.Current.Drifts.TryGetValue(srv.Name, out var list) ? list : [];

        var titleRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        titleRow.Children.Add(NotesLook.Line(srv.Name, "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush"));
        titleRow.Children.Add(McpLook.Badge(srv.TransportType.ToUpperInvariant(), McpLook.BadgeTone.Neutral));
        titleRow.Children.Add(McpLook.Badge(srv.Enabled ? "Enabled" : "Disabled", srv.Enabled ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        stack.Children.Add(titleRow);

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.toggle.{srv.Name}", Symbol.SwitchApps, srv.Enabled ? "Disable" : "Enable", () =>
        {
            _ = _mcp.ToggleServer(srv.Name, !srv.Enabled);
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill($"flash.mcp.srv.probe.{srv.Name}", Symbol.Find, _isProbing ? "Probing…" : "Probe Tools", () => _ = ProbeServerAsync(srv.Name), primary: true));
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
            _ = _probes.Remove(srv.Name);
            _selectedServer = LocalServerSelection;
            RenderAll();
        }));
        stack.Children.Add(actions);

        if (drifts.Count > 0)
        {
            var driftBody = new StackPanel { Spacing = FlashTokens.Space.S };
            driftBody.Children.Add(NotesLook.Line($"Schema Pin Drift Detected ({drifts.Count})", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashBadgeWarningFgBrush"));
            driftBody.Children.Add(McpLook.Wrapped(string.Join(", ", drifts), "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush"));
            driftBody.Children.Add(McpLook.ActionPill($"flash.mcp.srv.pin.{srv.Name}", Symbol.Accept, "Accept Updated Pin", () =>
            {
                _ = _mcp.AcceptPin(srv.Name);
                RenderAll();
            }, primary: true));
            stack.Children.Add(McpLook.Callout(driftBody, McpLook.BadgeTone.Warning));
        }

        // Configuration Card.
        var cfg = new StackPanel { Spacing = FlashTokens.Space.S };
        cfg.Children.Add(NotesLook.Line("Configuration", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
        var targetLine = srv.Args.Count > 0 ? $"{srv.Target} {string.Join(' ', srv.Args)}" : srv.Target;
        cfg.Children.Add(McpLook.MonoBox(targetLine));
        cfg.Children.Add(McpLook.Wrapped($"Gateway endpoint: http://{_mcp.Current.BindHost}:{_mcp.Current.Port}/s/{srv.Name}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));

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
            cfg.Children.Add(McpLook.Wrapped(string.Join(" · ", metaParts), "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }
        stack.Children.Add(McpLook.Card(cfg));

        // Probed Tools Card.
        var toolsCard = new StackPanel { Spacing = FlashTokens.Space.S };
        if (_probes.TryGetValue(srv.Name, out var probe))
        {
            toolsCard.Children.Add(NotesLook.Line($"Discovered Tools ({probe.Tools.Count})", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
            foreach (var tool in probe.Tools.Take(50))
            {
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
                var nameLabel = NotesLook.Line(tool.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
                nameLabel.FontFamily = NotesLook.Mono;
                row.Children.Add(nameLabel);
                row.Children.Add(McpLook.Badge(tool.IsMutating ? "Write" : "Read", tool.IsMutating ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Neutral));
                toolsCard.Children.Add(row);
            }
        }
        else
        {
            toolsCard.Children.Add(NotesLook.Line("Tools", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
            toolsCard.Children.Add(McpLook.Wrapped("Click Probe Tools above to inspect available tools and verify schema pins.", "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
        }
        stack.Children.Add(McpLook.Card(toolsCard));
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
            McpLook.ActionPill("flash.mcp.form.cancel", Symbol.Cancel, "Cancel", () =>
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
        var name = _srvName.Trim();
        var input = new McpServerSaveInput
        {
            Name = name,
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
            _selectedServer = name;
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
            if (await _mcp.ProbeServerAsync(name).ConfigureAwait(true) is { } probe)
            {
                _probes[name] = probe;
            }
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

    // 2. Client Sync tab.

    private void RenderClientsTab()
    {
        var clients = _mcp.Current.Clients;
        var detected = clients.Where(c => c.Detected).ToList();
        var missing = clients.Where(c => !c.Detected).ToList();
        var syncedCount = clients.Count(c => c.Synced);

        var summaryBar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        summaryBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        summaryBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        summaryBar.Children.Add(NotesLook.Line($"{detected.Count} detected · {syncedCount} synced", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush"));
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.preview", Symbol.Refresh, "Refresh Preview", () =>
        {
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.apply", Symbol.Sync, "Sync All Detected", () =>
        {
            _syncOutcomes = _mcp.ApplyClientSync();
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }, primary: true));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.clients.eject", Symbol.DisconnectDrive, "Eject All", () =>
        {
            _syncOutcomes = _mcp.EjectClients();
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }));
        Grid.SetColumn(actions, 1);
        summaryBar.Children.Add(actions);
        _body.Children.Add(summaryBar);

        var previewMap = _syncPreviews.ToDictionary(p => p.Id, StringComparer.Ordinal);
        if (detected.Count > 0)
        {
            _body.Children.Add(NotesLook.Line("Detected Clients", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextPrimaryBrush"));
            foreach (var client in detected)
            {
                _body.Children.Add(BuildClientSyncCard(client, previewMap));
            }
        }
        if (missing.Count > 0)
        {
            _body.Children.Add(NotesLook.Line("Not Installed", "SettingsHeading", FlashTokens.Font.Size.Heading3, "FlashTextSecondaryBrush"));
            foreach (var client in missing)
            {
                _body.Children.Add(BuildClientSyncCard(client, previewMap));
            }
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

    private Border BuildClientSyncCard(McpClientStatus client, Dictionary<string, McpClientSyncPreview> previewMap)
    {
        var hasPreview = previewMap.TryGetValue(client.Id, out var preview);
        var hasPending = hasPreview && (preview!.Add.Count > 0 || preview.Update.Count > 0 || preview.Remove.Count > 0);
        var dotTone = !client.Detected
            ? McpLook.BadgeTone.Neutral
            : client.Synced && !hasPending ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Warning;

        var layout = new Grid { ColumnSpacing = FlashTokens.Space.M };
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        layout.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var info = new StackPanel { Spacing = FlashTokens.Space.Xs };
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        head.Children.Add(McpLook.StatusDot(dotTone));
        head.Children.Add(NotesLook.Line(client.Name, "SettingsBodyMedium", FlashTokens.Font.Size.Body, client.Detected ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush"));
        if (client.Synced)
        {
            head.Children.Add(McpLook.Badge($"Synced ({client.ManagedServers.Count})", McpLook.BadgeTone.Success));
        }
        if (client.MaxTools is { } cap)
        {
            head.Children.Add(McpLook.Badge($"Cap: {cap}", McpLook.BadgeTone.Neutral));
        }
        info.Children.Add(head);

        var pathLine = McpLook.Wrapped(client.ConfigPath, "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        pathLine.FontFamily = NotesLook.Mono;
        info.Children.Add(pathLine);

        if (hasPreview && preview is not null)
        {
            var chips = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            chips.Children.Add(McpLook.Badge($"+{preview.Add.Count} Add", preview.Add.Count > 0 ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
            chips.Children.Add(McpLook.Badge($"~{preview.Update.Count} Update", preview.Update.Count > 0 ? McpLook.BadgeTone.Accent : McpLook.BadgeTone.Neutral));
            chips.Children.Add(McpLook.Badge($"-{preview.Remove.Count} Remove", preview.Remove.Count > 0 ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Neutral));
            info.Children.Add(chips);
            foreach (var warn in preview.Warnings)
            {
                info.Children.Add(McpLook.Badge(warn, McpLook.BadgeTone.Warning));
            }
        }
        Grid.SetColumn(info, 0);
        layout.Children.Add(info);

        var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        btns.Children.Add(McpLook.ActionPill($"flash.mcp.client.sync.{client.Id}", Symbol.Sync, "Sync", () =>
        {
            _syncOutcomes = _mcp.ApplyClientSync(new[] { client.Id });
            _syncPreviews = _mcp.PreviewClientSync();
            RenderAll();
        }, primary: client.Detected && (!client.Synced || hasPending)));
        if (client.Synced)
        {
            btns.Children.Add(McpLook.ActionPill($"flash.mcp.client.eject.{client.Id}", Symbol.DisconnectDrive, "Eject", () =>
            {
                _syncOutcomes = _mcp.EjectClients(new[] { client.Id });
                _syncPreviews = _mcp.PreviewClientSync();
                RenderAll();
            }));
        }
        Grid.SetColumn(btns, 1);
        layout.Children.Add(btns);
        return McpLook.Card(layout);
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
        var toolbar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        toolbar.Children.Add(McpLook.StatusDot(_mcp.IsWatchActive ? McpLook.BadgeTone.Success : McpLook.BadgeTone.Neutral));
        toolbar.Children.Add(NotesLook.Line(_mcp.IsWatchActive ? "Live" : "Paused", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush"));
        toolbar.Children.Add(McpLook.Badge($"Capture: {_mcp.Current.CaptureMode}", _mcp.Current.CaptureMode == McpValues.CaptureRedacted ? McpLook.BadgeTone.Accent : McpLook.BadgeTone.Warning));

        var srvFilter = Field(_watchServer, "Server", "flash.mcp.watch.server");
        srvFilter.TextChanged += (_, _) => _watchServer = srvFilter.Text;
        var cliFilter = Field(_watchClient, "Client", "flash.mcp.watch.client");
        cliFilter.TextChanged += (_, _) => _watchClient = cliFilter.Text;
        var kindFilter = Field(_watchKind, "Kind", "flash.mcp.watch.kind");
        kindFilter.TextChanged += (_, _) => _watchKind = kindFilter.Text;
        toolbar.Children.Add(srvFilter);
        toolbar.Children.Add(cliFilter);
        toolbar.Children.Add(kindFilter);
        toolbar.Children.Add(McpLook.ActionPill("flash.mcp.watch.refresh", Symbol.Refresh, "Apply", () =>
        {
            _watchEvents = _mcp.RecentWatch(100, _watchServer, _watchClient, _watchKind);
            RenderAll();
        }));
        _body.Children.Add(toolbar);

        if (_watchEvents.Count == 0)
        {
            _body.Children.Add(McpLook.Card(McpLook.Wrapped(
                "No redacted MCP traffic events recorded yet today. Tool calls through the gateway or Flash AI @mcp appear here automatically while Live Watch is open.",
                "SettingsNote", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush")));
            return;
        }

        foreach (var ev in _watchEvents)
        {
            var key = $"{ev.Timestamp}|{ev.Server}|{ev.Tool}|{ev.DurationMs}";
            var expanded = string.Equals(_expandedWatchKey, key, StringComparison.Ordinal);
            var tone = ev.Kind is "denied" or "throttled" || !ev.Ok
                ? McpLook.BadgeTone.Danger
                : ev.Kind == "drift" ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success;

            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var ts = NotesLook.Line(ev.Timestamp, "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
            ts.FontFamily = NotesLook.Mono;
            ts.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(ts, 0);
            row.Children.Add(ts);

            var badge = McpLook.Badge(ev.Ok ? ev.Kind : "error", tone);
            Grid.SetColumn(badge, 1);
            row.Children.Add(badge);

            var target = NotesLook.Line(ev.Tool is not null ? $"{ev.Server} · {ev.Tool}" : ev.Server, "SettingsBodyMedium", FlashTokens.Font.Size.Code, "FlashTextPrimaryBrush");
            target.FontFamily = NotesLook.Mono;
            target.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(target, 2);
            row.Children.Add(target);

            if (!string.IsNullOrEmpty(ev.Client))
            {
                var clientTag = McpLook.Badge(ev.Client, McpLook.BadgeTone.Neutral);
                Grid.SetColumn(clientTag, 3);
                row.Children.Add(clientTag);
            }

            var latencyTone = ev.DurationMs >= 1000 ? McpLook.BadgeTone.Danger : ev.DurationMs >= 250 ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success;
            var latency = McpLook.Badge($"{ev.DurationMs} ms", latencyTone);
            Grid.SetColumn(latency, 4);
            row.Children.Add(latency);

            var toggleBtn = new Button
            {
                Style = StyleOf("FooterButtonStyle"),
                Padding = new Thickness(0),
                BorderThickness = new Thickness(0),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Content = row,
            };
            toggleBtn.Click += (_, _) =>
            {
                _expandedWatchKey = expanded ? "" : key;
                RenderAll();
            };
            stack.Children.Add(toggleBtn);

            if (!string.IsNullOrEmpty(ev.Error))
            {
                stack.Children.Add(McpLook.Wrapped(ev.Error, "SettingsError", FlashTokens.Font.Size.SectionHeader, "FlashBadgeDangerFgBrush"));
            }
            if (expanded && !string.IsNullOrEmpty(ev.Args))
            {
                stack.Children.Add(McpLook.MonoBox(ev.Args));
            }
            _body.Children.Add(McpLook.Card(stack));
        }
    }

    // 5. Doctor tab.

    private void RenderDoctorTab()
    {
        var bar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var bannerText = _doctorReport is null
            ? "Run diagnostics to verify config, binaries, tokens, sync drift, and tool pins."
            : _doctorReport.Summary.Error == 0 && _doctorReport.Summary.Warn == 0
                ? $"All systems healthy ({_doctorReport.Summary.Ok} checks passed)"
                : $"{_doctorReport.Summary.Warn} warnings · {_doctorReport.Summary.Error} errors · {_doctorReport.Summary.Ok} OK";
        var bannerTone = _doctorReport is null
            ? McpLook.BadgeTone.Neutral
            : _doctorReport.Summary.Error > 0
                ? McpLook.BadgeTone.Danger
                : _doctorReport.Summary.Warn > 0 ? McpLook.BadgeTone.Warning : McpLook.BadgeTone.Success;

        var bannerRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        bannerRow.Children.Add(McpLook.StatusDot(bannerTone));
        bannerRow.Children.Add(NotesLook.Line(bannerText, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
        bar.Children.Add(bannerRow);

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        actions.Children.Add(McpLook.ActionPill("flash.mcp.doctor.static", Symbol.Repair, _isRunningDoctor ? "Checking…" : "Static Check", () => _ = RunDoctorAsync(probe: false)));
        actions.Children.Add(McpLook.ActionPill("flash.mcp.doctor.probe", Symbol.Sync, _isRunningDoctor ? "Probing…" : "Live Probe", () => _ = RunDoctorAsync(probe: true), primary: true));
        Grid.SetColumn(actions, 1);
        bar.Children.Add(actions);
        _body.Children.Add(McpLook.Card(bar));

        if (_doctorReport is null)
        {
            return;
        }

        foreach (var check in _doctorReport.Checks)
        {
            var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
            var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
            var tone = check.Severity switch
            {
                McpValues.SeverityError => McpLook.BadgeTone.Danger,
                McpValues.SeverityWarn => McpLook.BadgeTone.Warning,
                _ => McpLook.BadgeTone.Success,
            };
            head.Children.Add(McpLook.StatusDot(tone));
            head.Children.Add(NotesLook.Line(check.Title, "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
            head.Children.Add(McpLook.Badge(check.Category, McpLook.BadgeTone.Neutral));
            stack.Children.Add(head);
            stack.Children.Add(McpLook.Wrapped(check.Detail, "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
            if (!string.IsNullOrWhiteSpace(check.FixHint))
            {
                stack.Children.Add(McpLook.Callout(
                    McpLook.Wrapped($"Fix: {check.FixHint}", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush"),
                    McpLook.BadgeTone.Accent));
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
}
