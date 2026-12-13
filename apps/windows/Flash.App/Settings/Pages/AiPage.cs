using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Flash AI: on or off and the Tab opt-in; the default provider, model, temperature and reasoning with local model
/// detection; the local server addresses; the cloud API keys (masked, handed to the core once and cleared); the
/// custom AI Commands with JSON import and export; the profile, the custom instruction and opt-in memory. Built in
/// code from the page model; every look comes from the settings styles and tokens. What is typed survives a redraw,
/// except a key, which is never kept.
/// </summary>
internal sealed partial class AiPage : UserControl
{
    private readonly AiPageModel _model;
    private readonly StackPanel _body = new();
    private string _commandId = "";
    private string _commandTitle = "";
    private string _commandPrompt = "";
    private string _commandModel = "";
    private string _commandTemperature = "";
    private string _transfer = "";
    private string _memoryDraft = "";
    private string? _profileDraft;
    private string? _systemDraft;
    private string? _temperatureDraft;
    private string _customModel = "";
    private readonly Dictionary<string, string> _urlDrafts = new(StringComparer.Ordinal);

    public AiPage(SettingsPageHost host, AiPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var s = _model.State;
        _body.Children.Clear();
        _body.Children.Add(Title("AI"));
        _body.Children.Add(Card(
            Row("Flash AI", Switch(s.Enabled, "Flash AI", _model.SetEnabled, "flash.settings.ai.enabled"),
                _model.ErrorOf("enabled") is { } e ? Error(e) : Note("Free and private: use local models on this PC, or bring your own key. Prompts and answers are never logged.")),
            Row("Tab Asks AI", Switch(s.QuickAiTab, "Tab Asks AI", _model.SetQuickAiTab, "flash.settings.ai.tab"),
                _model.ErrorOf("tab") is { } t ? Error(t) : Note("When on, Tab on a typed root search opens Quick AI with what you typed. With nothing typed, Tab still opens the clipboard history."))));

        _body.Children.Add(Heading("Default Model"));
        _body.Children.Add(DefaultsCard());

        _body.Children.Add(Heading("Local Agent CLIs (Zero API Key)"));
        _body.Children.Add(CliAgentsCard());

        _body.Children.Add(Heading("Local Servers"));
        _body.Children.Add(LocalCard());

        _body.Children.Add(Heading("API Keys"));
        _body.Children.Add(KeysCard());

        _body.Children.Add(Heading("AI Commands"));
        _body.Children.Add(CommandsCard());
        _body.Children.Add(TransferCard());

        _body.Children.Add(Heading("Profile and Memory"));
        _body.Children.Add(ProfileCard());
        _body.Children.Add(MemoryCard());
    }

    private UIElement DefaultsCard()
    {
        var s = _model.State;
        var providers = s.Providers.Select(p => (p.Id, p.IsCli ? AiValues.CliDisplayName(p.Id, p.Name) : p.Name)).ToList();
        var models = _model.DefaultProviderModels;
        var modelBox = new ComboBox { MinWidth = FlashTokens.Settings.ControlMinWidth };
        AutomationProperties.SetAutomationId(modelBox, "flash.settings.ai.model");
        AutomationProperties.SetName(modelBox, "Model");
        foreach (var m in models)
        {
            modelBox.Items.Add(m.SupportsVision ? $"{m.Name} (vision)" : m.Name);
        }
        modelBox.SelectedIndex = models.ToList().FindIndex(m => m.Id == s.DefaultModel);
        modelBox.SelectionChanged += (_, _) =>
        {
            if (modelBox.SelectedIndex >= 0 && modelBox.SelectedIndex < models.Count && models[modelBox.SelectedIndex].Id != _model.State.DefaultModel)
            {
                _ = _model.SetDefaultModel(models[modelBox.SelectedIndex].Id);
            }
        };
        var custom = Field(_customModel, "Another model id (qwen2.5:14b)", "flash.settings.ai.custom-model");
        custom.TextChanged += (_, _) => _customModel = custom.Text;
        var temperature = Field(_temperatureDraft ?? s.Temperature, "0.7", "flash.settings.ai.temperature");
        temperature.TextChanged += (_, _) => _temperatureDraft = temperature.Text;
        var detect = _model.IsDiscovering
            ? Button("Detecting…", () => { }, automationId: "flash.settings.ai.detect")
            : Button("Detect Local Models", () => _ = Detect(), primary: true, automationId: "flash.settings.ai.detect");
        return Card(
            Row("Provider", Choices("aiProvider", providers, s.DefaultProvider, id => _model.SetDefaultProvider(id), "flash.settings.ai.provider"),
                _model.ErrorOf("provider") is { } p ? Error(p) : Note("Local providers run on this PC with no key. Cloud providers need your own key below.")),
            Row("Model", models.Count == 0 ? Note("No models listed for this provider.") : modelBox,
                Error(_model.ErrorOf("model"))),
            Row("Custom Model", Buttons(custom, Button("Use Model", () =>
            {
                if (_model.SetDefaultModel(_customModel))
                {
                    _customModel = "";
                }
            }, automationId: "flash.settings.ai.custom-model-use")),
                Note($"Now: {s.DefaultModel}")),
            Row("Temperature", Buttons(temperature, Button("Set", () =>
            {
                if (_model.SetTemperature(_temperatureDraft ?? temperature.Text))
                {
                    _temperatureDraft = null;
                }
            }, automationId: "flash.settings.ai.temperature-set")),
                _model.ErrorOf("temperature") is { } te ? Error(te) : Note("0 is focused and repeatable, 2 is creative.")),
            Row("Reasoning", Choices("aiEffort", AiValues.ReasoningEfforts, s.ReasoningEffort, _model.SetReasoningEffort, "flash.settings.ai.effort"),
                Note("How hard a reasoning model thinks before it answers.")),
            Row("Local & CLI Detection", detect, Note(_model.DiscoveryLine ?? "Probes Ollama, LM Studio, MLX, and installed Claude Code, Codex, and AGY CLIs.")));
    }

    private UIElement CliAgentsCard()
    {
        var s = _model.State;
        var detectBtn = _model.IsDiscovering
            ? Button("Detecting…", () => { }, automationId: "flash.settings.ai.cli.detect")
            : Button("Detect CLIs", () => _ = Detect(), automationId: "flash.settings.ai.cli.detect");
        var rows = new List<UIElement>
        {
            Row("Installed CLI Agents", detectBtn,
                Note("Use your existing local Claude Code, Codex, or AGY CLI login with zero API keys. Invoked safely via stdin/argv with no shell.")),
        };
        foreach (var provider in _model.CliProviders)
        {
            var id = provider.Id;
            var label = AiValues.CliDisplayName(id, provider.Name);
            var isSelected = string.Equals(AiValues.ProviderId(s.DefaultProvider), id, StringComparison.Ordinal);
            var status = provider.CliInstalled
                ? string.IsNullOrWhiteSpace(provider.CliVersion) ? "Detected on PATH" : $"Installed · {provider.CliVersion}"
                : "Not detected · click Detect CLIs after installing";
            var action = Button(
                isSelected ? "Active" : "Use",
                () => _ = _model.SelectCliProvider(id),
                primary: provider.CliInstalled && !isSelected,
                automationId: $"flash.settings.ai.cli.select.{id}");
            action.IsEnabled = !isSelected;
            rows.Add(Row(label, action, Note(status)));
        }
        return Card(rows.ToArray());
    }

    private async Task Detect()
    {
        try
        {
            await _model.DetectLocalModelsAsync().ConfigureAwait(true);
        }
        catch (InvalidOperationException e)
        {
            AppLog.Warn($"ai model detection failed type={e.GetType().Name}");
        }
    }

    private UIElement LocalCard()
    {
        var rows = new List<UIElement>();
        foreach (var provider in _model.LocalProviders)
        {
            var id = provider.Id;
            var field = Field(_urlDrafts.GetValueOrDefault(id, provider.BaseUrl), "http://127.0.0.1", $"flash.settings.ai.url.{id}");
            field.TextChanged += (_, _) => _urlDrafts[id] = field.Text;
            rows.Add(Row(provider.Name, Buttons(field, Button("Save", () =>
            {
                if (_model.SetLocalUrl(id, _urlDrafts.GetValueOrDefault(id, field.Text)))
                {
                    _ = _urlDrafts.Remove(id);
                }
            }, automationId: $"flash.settings.ai.url-save.{id}")),
                _model.ErrorOf("url." + id) is { } error ? Error(error) : Note("Only an address on this PC is used.")));
        }
        return rows.Count == 0 ? Card(Row("Local Servers", null, Note("No local providers."))) : Card(rows.ToArray());
    }

    private UIElement KeysCard()
    {
        var rows = new List<UIElement>();
        foreach (var provider in _model.CloudProviders)
        {
            var id = provider.Id;
            var box = new PasswordBox { PlaceholderText = provider.HasKey ? "Replace the saved key" : "Paste your API key", MinWidth = FlashTokens.Settings.ControlMinWidth };
            AutomationProperties.SetAutomationId(box, $"flash.settings.ai.key.{id}");
            AutomationProperties.SetName(box, $"{provider.Name} API key");
            var save = Button("Save Key", () =>
            {
                // The key leaves the field for the core at once; the field is cleared whatever the answer.
                var key = box.Password;
                box.Password = "";
                _ = _model.SaveApiKey(id, key);
            }, automationId: $"flash.settings.ai.key-save.{id}");
            var controls = provider.HasKey
                ? Buttons(box, save, Button("Delete Key", () => _model.DeleteApiKey(id), automationId: $"flash.settings.ai.key-delete.{id}"))
                : Buttons(box, save);
            rows.Add(Row(provider.Name, controls,
                _model.ErrorOf("key." + id) is { } error ? Error(error) : Note(provider.HasKey ? "Key saved in Windows Credential Manager." : "No key saved.")));
        }
        return Card(rows.ToArray());
    }

    private UIElement CommandsCard()
    {
        var builtins = _model.BuiltinCommands;
        var custom = _model.CustomCommands;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note(builtins.Count == 0
            ? "Prompts use {selection}, {clipboard} and {argument}."
            : $"Built in: {string.Join(", ", builtins.Select(c => c.Title))}. Your own commands use {{selection}}, {{clipboard}} and {{argument}}."));
        var list = List(custom.Count, i => (custom[i].Title, custom[i].Model.Length > 0 ? custom[i].Model : "Default model", false), "flash.settings.ai.commands");
        list.SelectionChanged += (_, _) =>
        {
            if (list.SelectedIndex >= 0 && list.SelectedIndex < custom.Count)
            {
                var c = custom[list.SelectedIndex];
                (_commandId, _commandTitle, _commandPrompt, _commandModel, _commandTemperature) = (c.Id, c.Title, c.Prompt, c.Model, c.Temperature);
                Build();
            }
        };
        stack.Children.Add(custom.Count == 0 ? Note("No commands of your own yet.") : list);
        var title = Field(_commandTitle, "Title (Make It Shorter)", "flash.settings.ai.command-title");
        title.TextChanged += (_, _) => _commandTitle = title.Text;
        var prompt = Multiline(_commandPrompt, "Prompt (Shorten this text: {selection})", "flash.settings.ai.command-prompt");
        prompt.TextChanged += (_, _) => _commandPrompt = prompt.Text;
        var model = Field(_commandModel, "Model (empty for the default)", "flash.settings.ai.command-model");
        model.TextChanged += (_, _) => _commandModel = model.Text;
        var temperature = Field(_commandTemperature, "Temperature (empty for the default)", "flash.settings.ai.command-temperature");
        temperature.TextChanged += (_, _) => _commandTemperature = temperature.Text;
        stack.Children.Add(Note(_commandId.Length == 0 ? "New command" : $"Editing {_commandTitle}"));
        stack.Children.Add(title);
        stack.Children.Add(prompt);
        stack.Children.Add(Buttons(model, temperature));
        stack.Children.Add(Buttons(
            Button("Save Command", () =>
            {
                if (_model.SaveCommand(_commandId, _commandTitle, _commandPrompt, "", _commandModel, _commandTemperature))
                {
                    ClearCommandDraft();
                }
            }, primary: true, automationId: "flash.settings.ai.command-save"),
            Button("New Command", () =>
            {
                ClearCommandDraft();
                Build();
            }, automationId: "flash.settings.ai.command-new"),
            Button("Delete Command", () =>
            {
                if (_commandId.Length > 0 && _model.DeleteCommand(_commandId))
                {
                    ClearCommandDraft();
                }
            }, automationId: "flash.settings.ai.command-delete")));
        stack.Children.Add(Error(_model.ErrorOf("commands")));
        return Card(stack);
    }

    private void ClearCommandDraft() =>
        (_commandId, _commandTitle, _commandPrompt, _commandModel, _commandTemperature) = ("", "", "", "", "");

    private UIElement TransferCard()
    {
        var field = Multiline(_transfer, "Paste exported AI Commands here", "flash.settings.ai.transfer");
        field.TextChanged += (_, _) => _transfer = field.Text;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note("Export fills the field with your own commands as JSON; Import adds the commands in the field."));
        stack.Children.Add(field);
        stack.Children.Add(Buttons(
            Button("Export Commands", () =>
            {
                if (_model.ExportCommands() is { } json)
                {
                    _transfer = json;
                    Build();
                }
            }, automationId: "flash.settings.ai.export"),
            Button("Import Commands", () =>
            {
                if (_model.ImportCommands(_transfer) is not null)
                {
                    _transfer = "";
                }
            }, automationId: "flash.settings.ai.import")));
        stack.Children.Add(Error(_model.ErrorOf("transfer")));
        return Card(stack);
    }

    private UIElement ProfileCard()
    {
        var s = _model.State;
        var profile = Multiline(_profileDraft ?? s.Profile, "About you: your role, languages, how you like answers", "flash.settings.ai.profile");
        profile.TextChanged += (_, _) => _profileDraft = profile.Text;
        var system = Multiline(_systemDraft ?? s.SystemPrompt, "Custom instruction for every answer", "flash.settings.ai.system");
        system.TextChanged += (_, _) => _systemDraft = system.Text;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note("Kept on this PC and added to what the model is told."));
        stack.Children.Add(profile);
        stack.Children.Add(Buttons(Button("Save Profile", () =>
        {
            if (_model.SetProfile(_profileDraft ?? profile.Text))
            {
                _profileDraft = null;
            }
        }, automationId: "flash.settings.ai.profile-save")));
        stack.Children.Add(Error(_model.ErrorOf("profile")));
        stack.Children.Add(system);
        stack.Children.Add(Buttons(Button("Save Instruction", () =>
        {
            if (_model.SetSystemPrompt(_systemDraft ?? system.Text))
            {
                _systemDraft = null;
            }
        }, automationId: "flash.settings.ai.system-save")));
        stack.Children.Add(Error(_model.ErrorOf("system")));
        return Card(stack);
    }

    private UIElement MemoryCard()
    {
        var memories = _model.Memories;
        var list = List(memories.Count, i => (memories[i].Content, null, false), "flash.settings.ai.memories");
        var field = Field(_memoryDraft, "Something to remember (I prefer metric units)", "flash.settings.ai.memory-text");
        field.TextChanged += (_, _) => _memoryDraft = field.Text;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Row("Use Memories", Switch(_model.State.MemoryEnabled, "Use Memories", _model.SetMemoryEnabled, "flash.settings.ai.memory-enabled"),
            Note("Off by default. When on, the memories below go into every prompt. They stay on this PC.")));
        stack.Children.Add(memories.Count == 0 ? Note("No memories.") : list);
        stack.Children.Add(Buttons(
            field,
            Button("Add Memory", () =>
            {
                if (_model.AddMemory(_memoryDraft))
                {
                    _memoryDraft = "";
                }
            }, automationId: "flash.settings.ai.memory-add"),
            Button("Delete Memory", () =>
            {
                if (list.SelectedIndex >= 0 && list.SelectedIndex < memories.Count)
                {
                    _ = _model.DeleteMemory(memories[list.SelectedIndex].Id);
                }
            }, automationId: "flash.settings.ai.memory-delete"),
            Button("Clear Memories", () => _model.ClearMemories(), automationId: "flash.settings.ai.memory-clear")));
        stack.Children.Add(Error(_model.ErrorOf("memories")));
        return Card(stack);
    }

    private static TextBox Multiline(string text, string placeholder, string automationId)
    {
        var box = Field(text, placeholder, automationId);
        box.AcceptsReturn = true;
        box.TextWrapping = TextWrapping.Wrap;
        return box;
    }
}
