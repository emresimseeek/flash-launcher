using Flash.App.AI;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Providers &amp; Models: a card per provider (CLI agents, local servers, cloud providers) with its live status dot
/// and line, Test Connection (latency or a categorized error) and Fetch Models; the local addresses and the cloud
/// keys (a key leaves its box for the core at once and is never kept); the custom OpenAI-compatible endpoint; and
/// the Model Routing card, whose Chat and Quick AI pickers list only usable models.
/// </summary>
internal sealed partial class AiPage
{
    private readonly Dictionary<string, ProviderCard> _cards = new(StringComparer.Ordinal);
    private readonly StackPanel _cliCards = new();
    private readonly StackPanel _localCards = new();
    private readonly StackPanel _cloudCards = new();
    private readonly ContentControl _chatRoute = new() { IsTabStop = false };
    private readonly ContentControl _quickRoute = new() { IsTabStop = false };
    private readonly TextBlock _routeLine = StatusLine();
    private readonly TextBlock _detectLine = StatusLine();
    private readonly TextBlock _customError = StatusLine();
    private TextBox? _temperature;
    private StackPanel? _effort;
    private TextBox? _customName;
    private TextBox? _customUrl;
    private string _providerShape = "";
    private string _routeShape = "";

    private sealed class ProviderCard
    {
        public required Grid Root { get; init; }
        public required TextBlock Name { get; init; }
        public required Ellipse Dot { get; init; }
        public required TextBlock Status { get; init; }
        public required TextBlock Error { get; init; }
        public required Button Test { get; init; }
        public Button? Fetch { get; init; }
        public required Button Use { get; init; }
        public TextBox? Url { get; init; }
        public PasswordBox? Key { get; init; }
        public Button? DeleteKey { get; init; }
    }

    private void BuildProviders(StackPanel panel)
    {
        panel.Children.Add(Heading("Local Agent CLIs"));
        panel.Children.Add(Wrap(_cliCards));
        panel.Children.Add(Heading("Local Servers"));
        panel.Children.Add(Wrap(_localCards));
        panel.Children.Add(Heading("Cloud Providers"));
        panel.Children.Add(Wrap(_cloudCards));
        panel.Children.Add(Heading("Custom OpenAI-Compatible"));
        panel.Children.Add(CustomCard());
        panel.Children.Add(Heading("Model Routing"));
        panel.Children.Add(RoutingCard());
    }

    // A group's cards share one framed card with hairlines between them.
    private static Border Wrap(StackPanel rows) => Card(rows);

    private void RefreshProviders()
    {
        var s = _model.State;
        var shape = string.Join(',', s.Providers.Select(p => $"{p.Id}:{p.IsCli}:{p.IsLocal}"));
        if (shape != _providerShape)
        {
            _providerShape = shape;
            Fill(_cliCards, _model.CliProviders);
            Fill(_localCards, _model.LocalProviders);
            Fill(_cloudCards, _model.CloudProviders);
        }
        foreach (var provider in s.Providers)
        {
            if (_cards.TryGetValue(provider.Id, out var card))
            {
                PaintCard(card, provider);
            }
        }
        if (_model.CustomProvider is { } custom && _cards.TryGetValue(custom.Id, out var customCard))
        {
            PaintCard(customCard, custom);
        }
        if (_customName is not null)
        {
            SetField(_customName, s.Routing.CustomOpenAiName);
        }
        if (_customUrl is not null)
        {
            SetField(_customUrl, s.Routing.CustomOpenAiUrl);
        }
        SetLine(_customError, _model.ErrorOf("custom"), "FlashStatusDangerBrush");
        RefreshRouting();
    }

    private void Fill(StackPanel rows, IReadOnlyList<AiProvider> providers)
    {
        rows.Children.Clear();
        for (var i = 0; i < providers.Count; i++)
        {
            if (i > 0)
            {
                rows.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
            }
            rows.Children.Add(BuildCard(providers[i]).Root);
        }
        if (providers.Count == 0)
        {
            rows.Children.Add(Row("None", null, Note("The core lists no provider here.")));
        }
    }

    private ProviderCard BuildCard(AiProvider provider)
    {
        var id = provider.Id;
        var (symbol, tone) = ProviderBadge(provider);
        var icon = AiCodeLook.Jewel(symbol, tone, FlashTokens.Ai.ProviderIconSize, FlashTokens.Ai.ProviderCardRadius - FlashTokens.Space.Xs, FlashTokens.Icon.Semantic.Size);
        icon.VerticalAlignment = VerticalAlignment.Center;
        var name = Text(AiValues.DisplayName(provider), "SettingsBodyMedium");
        var dot = Dot();
        var status = new TextBlock { Style = StyleOf("SettingsNote"), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        var statusRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        statusRow.Children.Add(dot);
        statusRow.Children.Add(status);
        var words = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(name);
        words.Children.Add(statusRow);

        var test = Button("Test", () => _ = RunAsync(() => _model.TestProviderAsync(id)), automationId: $"flash.settings.ai.test.{id}");
        test.MinWidth = FlashTokens.Settings.ControlHeight + FlashTokens.Settings.ControlHeight + FlashTokens.Space.L;
        ToolTipService.SetToolTip(test, "Test Connection");
        var fetch = provider.IsCli ? null : Button("Fetch Models", () => _ = RunAsync(() => _model.FetchModelsAsync(id)), automationId: $"flash.settings.ai.fetch.{id}");
        if (fetch is not null)
        {
            fetch.MinWidth = FlashTokens.Settings.ControlMinWidth;
        }
        var use = Button("Use for Chat", () => _ = _model.SetDefaultProvider(id), automationId: $"flash.settings.ai.use.{id}");
        use.MinWidth = FlashTokens.Settings.ControlMinWidth;
        var actions = fetch is null ? Buttons(test, use) : Buttons(test, fetch, use);
        actions.HorizontalAlignment = HorizontalAlignment.Right;
        actions.VerticalAlignment = VerticalAlignment.Center;

        var grid = new Grid
        {
            Padding = new Thickness(SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical, SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical),
            ColumnSpacing = SettingsLayout.ColumnGap,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetColumn(words, 1);
        Grid.SetColumn(actions, 2);
        grid.Children.Add(icon);
        grid.Children.Add(words);
        grid.Children.Add(actions);
        AutomationProperties.SetAutomationId(grid, $"flash.settings.ai.provider.{id}");

        TextBox? url = null;
        PasswordBox? key = null;
        Button? deleteKey = null;
        UIElement? config = null;
        if (provider.IsLocal && !provider.IsCli)
        {
            url = Field(provider.BaseUrl, "http://127.0.0.1", $"flash.settings.ai.url.{id}");
            var field = url;
            var saveUrl = Button("Save Address", () => _ = _model.SetLocalUrl(id, field.Text), automationId: $"flash.settings.ai.url-save.{id}");
            saveUrl.MinWidth = FlashTokens.Settings.ControlMinWidth;
            config = FieldWithActions(field, saveUrl);
        }
        else if (!provider.IsCli && !provider.IsLocal)
        {
            key = KeyBox(provider);
            var box = key;
            var save = Button("Save Key", () =>
            {
                // The key leaves the field for the core at once; the field is cleared whatever the answer.
                var typed = box.Password;
                box.Password = "";
                _ = _model.SaveApiKey(id, typed);
            }, automationId: $"flash.settings.ai.key-save.{id}");
            save.MinWidth = FlashTokens.Settings.ControlMinWidth;
            deleteKey = Button("Delete Key", () => _model.DeleteApiKey(id), automationId: $"flash.settings.ai.key-delete.{id}");
            deleteKey.MinWidth = FlashTokens.Settings.ControlMinWidth;
            config = FieldWithActions(box, save, deleteKey);
        }
        var nextRow = 1;
        if (config is FrameworkElement c)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            c.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
            Grid.SetRow(c, nextRow++);
            Grid.SetColumn(c, 0);
            Grid.SetColumnSpan(c, 3);
            grid.Children.Add(c);
        }
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var error = StatusLine();
        error.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
        Grid.SetRow(error, nextRow);
        Grid.SetColumn(error, 0);
        Grid.SetColumnSpan(error, 3);
        grid.Children.Add(error);

        var card = new ProviderCard
        {
            Root = grid,
            Name = name,
            Dot = dot,
            Status = status,
            Error = error,
            Test = test,
            Fetch = fetch,
            Use = use,
            Url = url,
            Key = key,
            DeleteKey = deleteKey,
        };
        _cards[id] = card;
        PaintCard(card, provider);
        return card;
    }

    private static PasswordBox KeyBox(AiProvider provider)
    {
        var box = new PasswordBox
        {
            PlaceholderText = provider.HasKey ? "Replace the saved key" : "Paste your API key",
            Height = FlashTokens.Settings.ControlHeight,
            VerticalAlignment = VerticalAlignment.Center,
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetAutomationId(box, $"flash.settings.ai.key.{provider.Id}");
        AutomationProperties.SetName(box, $"{provider.Name} API key");
        return box;
    }

    private void PaintCard(ProviderCard card, AiProvider provider)
    {
        var id = provider.Id;
        var test = _model.TestResultOf(id);
        card.Name.Text = AiValues.DisplayName(provider);
        card.Status.Text = _model.IsBusy(id) ? "Checking…" : _model.StatusLineOf(provider);
        PaintDot(card.Dot, provider, test);
        card.Test.IsEnabled = !_model.IsBusy(id);
        card.Test.Content = _model.IsBusy(id) ? "Testing…" : "Test";
        if (card.Fetch is { } fetch)
        {
            fetch.IsEnabled = !_model.IsBusy(id);
        }
        var isDefault = AiValues.ProviderId(_model.State.DefaultProvider) == AiValues.ProviderId(id);
        card.Use.Content = isDefault ? "Chat Default" : "Use for Chat";
        card.Use.IsEnabled = !isDefault;
        if (card.Url is { } url)
        {
            SetField(url, provider.BaseUrl);
        }
        if (card.Key is { } key)
        {
            key.PlaceholderText = provider.HasKey ? "Replace the saved key" : "Paste your API key";
        }
        if (card.DeleteKey is { } delete)
        {
            delete.Visibility = provider.HasKey ? Visibility.Visible : Visibility.Collapsed;
        }
        var line = _model.ErrorOf("key." + AiValues.ProviderId(id)) ?? _model.ErrorOf("url." + AiValues.ProviderId(id))
            ?? _model.ErrorOf("test." + AiValues.ProviderId(id)) ?? _model.ErrorOf("fetch." + AiValues.ProviderId(id))
            ?? (test is { Ok: false, Message.Length: > 0 } ? test.Message : null);
        SetLine(card.Error, line, "FlashStatusDangerBrush");
    }

    private Border CustomCard()
    {
        var routing = _model.State.Routing;
        _customName = Field(routing.CustomOpenAiName, "Name, like Groq", "flash.settings.ai.custom.name");
        _customUrl = Field(routing.CustomOpenAiUrl, "https://api.example.com/v1", "flash.settings.ai.custom.url");
        var save = Button("Save Endpoint", () => _ = _model.SaveCustomOpenAi(_customName.Text, _customUrl.Text), primary: true, automationId: "flash.settings.ai.custom.save");
        save.MinWidth = FlashTokens.Settings.ControlMinWidth;
        var bar = FieldsWithActions(
            _customName, new GridLength(1, GridUnitType.Star),
            _customUrl, new GridLength(2, GridUnitType.Star),
            save);
        var stack = Padded(
            Note("Any OpenAI-compatible service (Groq, DeepSeek, Together, Mistral, LiteLLM): an https address, and a key if it needs one."),
            bar);
        stack.Children.Add(_customError);
        var rows = new StackPanel();
        rows.Children.Add(stack);
        if (_model.CustomProvider is { } custom)
        {
            rows.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
            rows.Children.Add(BuildCard(custom).Root);
        }
        return Card(rows);
    }

    private Border RoutingCard()
    {
        _temperature = Field(_model.State.Temperature, "0.7", "flash.settings.ai.temperature");
        _temperature.MinWidth = FlashTokens.Settings.ControlMinWidth;
        var temperature = _temperature;
        _effort = Segments("aiEffort", AiValues.ReasoningEfforts, _model.State.ReasoningEffort, _model.SetReasoningEffort, "flash.settings.ai.effort");
        var detect = Button("Detect Local Models", () => _ = RunAsync(_model.DetectLocalModelsAsync), automationId: "flash.settings.ai.detect");
        var fetchAll = Button("Fetch All Models", () => _ = RunAsync(() => _model.FetchModelsAsync()), automationId: "flash.settings.ai.fetch-all");
        return Card(
            Row("Chat Default", _chatRoute, Note("New chats use this. Only models of ready providers are listed.")),
            Row("Quick AI & Selection", _quickRoute, _routeLine),
            Row("Temperature", Buttons(temperature, Button("Set", () => _ = _model.SetTemperature(temperature.Text), automationId: "flash.settings.ai.temperature-set")),
                Note("0 is focused and repeatable, 2 is creative.")),
            Row("Reasoning", _effort, Note("How hard a reasoning model thinks before it answers.")),
            Row("Discovery", Buttons(detect, fetchAll), _detectLine));
    }

    private void RefreshRouting()
    {
        var s = _model.State;
        var usable = _model.UsableModels;
        var shape = string.Join(',', usable.Select(m => $"{m.ProviderId}/{m.Id}"))
            + $"|{s.DefaultProvider}/{s.DefaultModel}|{s.Routing.QuickProvider}/{s.Routing.QuickModel}|{s.EffectiveDefaultProvider}";
        var open = _chatRoute.Content is ComboBox { IsDropDownOpen: true } || _quickRoute.Content is ComboBox { IsDropDownOpen: true };
        if (shape != _routeShape && !open)
        {
            _routeShape = shape;
            _chatRoute.Content = AiLook.ModelPicker(s, s.DefaultProvider, s.DefaultModel, (p, m) => _ = _model.SetChatRoute(p, m), "flash.settings.ai.route.chat");
            _quickRoute.Content = QuickPicker(s);
        }
        SetLine(_routeLine, _model.ErrorOf("quick-route") ?? _model.ErrorOf("chat-route")
            ?? (s.Routing.QuickProvider.Length == 0 ? "Follows the chat default." : "Its own route, for fast answers."),
            _model.ErrorOf("quick-route") is null && _model.ErrorOf("chat-route") is null ? "FlashTextSecondaryBrush" : "FlashStatusDangerBrush");
        if (_temperature is not null)
        {
            SetField(_temperature, s.Temperature);
        }
        if (_effort is not null)
        {
            SetChoice(_effort, AiValues.ReasoningEfforts, s.ReasoningEffort);
        }
        SetLine(_detectLine, _model.IsDiscovering ? "Looking for local models…" : _model.ErrorOf("temperature") ?? _model.DiscoveryLine
            ?? "Probes Ollama, LM Studio, MLX and the installed CLI agents on this PC.");
    }

    // The Quick AI picker: "Same as Chat" first, then the usable models.
    private ComboBox QuickPicker(Flash.Kit.AI.AiState s)
    {
        var box = Combo();
        AutomationProperties.SetAutomationId(box, "flash.settings.ai.route.quick");
        AutomationProperties.SetName(box, "Quick AI model");
        var models = s.UsableModels();
        box.Items.Add("Same as Chat");
        foreach (var m in models)
        {
            box.Items.Add(AiLook.PickerLabel(s, m));
        }
        var index = s.Routing.QuickProvider.Length == 0
            ? 0
            : models.ToList().FindIndex(m => m.ProviderId == AiValues.ProviderId(s.Routing.QuickProvider) && m.Id == s.Routing.QuickModel) + 1;
        if (index <= 0 && s.Routing.QuickProvider.Length > 0)
        {
            box.Items.Add($"{s.Routing.QuickProvider} · {s.Routing.QuickModel}");
            index = box.Items.Count - 1;
        }
        box.SelectedIndex = index;
        box.SelectionChanged += (_, _) =>
        {
            var i = box.SelectedIndex;
            if (i == 0 && s.Routing.QuickProvider.Length > 0)
            {
                _ = _model.SetQuickRoute("", "");
            }
            else if (i > 0 && i <= models.Count)
            {
                _ = _model.SetQuickRoute(models[i - 1].ProviderId, models[i - 1].Id);
            }
        };
        return box;
    }

    private static (Symbol Symbol, string Tone) ProviderBadge(AiProvider provider)
    {
        var pid = AiValues.ProviderId(provider.Id);
        return pid switch
        {
            "claude_cli" or "claude-code" or "claude" => (Symbol.Message, "Orange"),
            "codex_cli" or "codex" => (Symbol.Repair, "Green"),
            "agy_cli" or "agy" or "antigravity" => (Symbol.SolidStar, "Purple"),
            "ollama" => (Symbol.Home, "Blue"),
            "lmstudio" or "lm_studio" or "lm-studio" => (Symbol.AllApps, "Pink"),
            "openai" => (Symbol.Globe, "Green"),
            "anthropic" => (Symbol.Message, "Orange"),
            "gemini" or "google" => (Symbol.SolidStar, "Blue"),
            "openrouter" => (Symbol.Sync, "Purple"),
            _ when pid == AiValues.CustomOpenAi => (Symbol.Link, "Orange"),
            _ when provider.IsCli => (Symbol.Keyboard, "Purple"),
            _ when provider.IsLocal => (Symbol.Home, "Blue"),
            _ => (Symbol.World, "Green"),
        };
    }

    private static async Task RunAsync(Func<Task> work)
    {
        try
        {
            await work().ConfigureAwait(true);
        }
        catch (InvalidOperationException e)
        {
            AppLog.Warn($"ai settings task failed type={e.GetType().Name}");
        }
    }
}
