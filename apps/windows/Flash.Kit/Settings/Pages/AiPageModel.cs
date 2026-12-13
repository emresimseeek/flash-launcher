using Flash.Kit.AI;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Flash AI: on or off and the Tab opt-in, the default provider and model with local model discovery, the local
/// server addresses and the cloud API keys (kept in Credential Manager by the core; a typed key is handed over once
/// and never held here), the custom AI Commands with JSON import and export, and the profile and opt-in memory.
/// Settings writes go through the core, which checks them. Prompts, profile text and memories are the user's and
/// are never logged.
/// </summary>
public sealed class AiPageModel : PageModel
{
    /// <summary>The sections whose change reloads this model (an AiChanged event reloads "ai" too, when more than
    /// the stream changed).</summary>
    public static IReadOnlyList<string> Sections { get; } = ["ai"];

    private readonly AiController _ai;
    private string _fingerprint = "";

    /// <summary>A model over the core.</summary>
    public AiPageModel(ICoreClient core) : base(core)
    {
        _ai = new AiController(new CoreAi(core), new NoDesktop(), line => LastLine = line);
    }

    /// <summary>The state now (settings, providers, models, counts).</summary>
    public AiState State { get; private set; } = AiState.Empty;

    /// <summary>Installed/available local agent CLIs (zero API key).</summary>
    public IReadOnlyList<AiProvider> CliProviders => State.Providers.Where(p => p.IsCli).ToList();

    /// <summary>The local HTTP model servers that run on this PC.</summary>
    public IReadOnlyList<AiProvider> LocalProviders => State.Providers.Where(p => p.IsLocal && !p.IsCli).ToList();

    /// <summary>The cloud providers that need an API key.</summary>
    public IReadOnlyList<AiProvider> CloudProviders => State.Providers.Where(p => !p.IsLocal && !p.IsCli).ToList();

    /// <summary>The default provider's models.</summary>
    public IReadOnlyList<AiModel> DefaultProviderModels => State.ModelsOf(State.DefaultProvider);

    /// <summary>The built-in AI Commands.</summary>
    public IReadOnlyList<AiCommand> BuiltinCommands { get; private set; } = [];

    /// <summary>The user's own AI Commands.</summary>
    public IReadOnlyList<AiCommand> CustomCommands { get; private set; } = [];

    /// <summary>The saved memories, newest first.</summary>
    public IReadOnlyList<AiMemory> Memories { get; private set; } = [];

    /// <summary>The last line a command gave (a refusal, a found count).</summary>
    public string? LastLine { get; private set; }

    /// <summary>The discovery's line, or null before one ran.</summary>
    public string? DiscoveryLine { get; private set; }

    /// <summary>Whether a discovery runs.</summary>
    public bool IsDiscovering { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _ai.Refresh();
        State = _ai.Current;
        _fingerprint = State.ConfigFingerprint();
        var commands = _ai.Commands();
        BuiltinCommands = commands.Where(c => c.IsBuiltin).ToList();
        CustomCommands = commands.Where(c => !c.IsBuiltin).ToList();
        Memories = _ai.Memories();
        RaiseChanged();
    }

    /// <summary>An AiChanged event: reloads only when more than the stream changed, so a streaming answer never
    /// redraws the page under a half-typed field. True when it reloaded.</summary>
    public bool OnAiChanged()
    {
        _ = _ai.Refresh();
        if (_ai.Current.ConfigFingerprint() == _fingerprint)
        {
            return false;
        }
        Reload();
        return true;
    }

    /// <summary>Turns Flash AI on or off.</summary>
    public void SetEnabled(bool on) => WriteBool("enabled", "ai.enabled", on);

    /// <summary>Lets Tab on a typed root query open Quick AI instead of the clipboard history.</summary>
    public void SetQuickAiTab(bool on) => WriteBool("tab", "ai.quick_ai_tab", on);

    /// <summary>Lets saved memories go into prompts.</summary>
    public void SetMemoryEnabled(bool on) => WriteBool("memory", "ai.memory_enabled", on);

    /// <summary>Picks the default provider; when the default model is not one of its models, its first model
    /// becomes the default too.</summary>
    public bool SetDefaultProvider(string providerId)
    {
        var provider = State.ProviderOf(providerId);
        if (provider is null)
        {
            SetError("provider", "Pick one of the listed providers.");
            RaiseChanged();
            return false;
        }
        var models = State.ModelsOf(provider.Id);
        var keepModel = models.Count == 0 || models.Any(m => m.Id == State.DefaultModel);
        return Write("provider", () =>
        {
            Core.SetSetting("ai.default_provider", Toml.Quote(provider.Id));
            if (!keepModel)
            {
                Core.SetSetting("ai.default_model", Toml.Quote(models[0].Id));
            }
        });
    }

    /// <summary>Sets the default model; any id the provider serves may be typed.</summary>
    public bool SetDefaultModel(string model)
    {
        var id = model.Trim();
        if (id.Length == 0)
        {
            SetError("model", "Type or pick a model.");
            RaiseChanged();
            return false;
        }
        return Write("model", () => Core.SetSetting("ai.default_model", Toml.Quote(id)));
    }

    /// <summary>Sets the temperature from what the user typed (0 to 2).</summary>
    public bool SetTemperature(string typed)
    {
        if (AiValues.Temperature(typed) is not { } value)
        {
            SetError("temperature", "Use a number from 0 to 2, like 0.7.");
            RaiseChanged();
            return false;
        }
        return Write("temperature", () => Core.SetSetting("ai.temperature", Toml.Quote(value)));
    }

    /// <summary>Picks the reasoning effort.</summary>
    public void SetReasoningEffort(string effort)
    {
        var value = AiValues.ReasoningEfforts.Any(e => e.Value == effort) ? effort : "medium";
        _ = Write("effort", () => Core.SetSetting("ai.reasoning_effort", Toml.Quote(value)));
    }

    /// <summary>Sets a local server's address; only an http(s) address on this PC is taken.</summary>
    public bool SetLocalUrl(string providerId, string url)
    {
        var control = "url." + AiValues.ProviderId(providerId);
        if (AiValues.UrlKey(providerId) is not { } key)
        {
            return false;
        }
        if (!AiValues.IsLoopbackUrl(url))
        {
            SetError(control, "Use an http address on this PC, like http://127.0.0.1:11434.");
            RaiseChanged();
            return false;
        }
        return Write(control, () => Core.SetSetting(key, Toml.Quote(url.Trim().TrimEnd('/'))));
    }

    /// <summary>Sets the personal profile (kept on this PC).</summary>
    public bool SetProfile(string text) => Write("profile", () => Core.SetSetting("ai.profile", Toml.Quote(text.Trim())));

    /// <summary>Sets the custom system instruction.</summary>
    public bool SetSystemPrompt(string text) => Write("system", () => Core.SetSetting("ai.system_prompt", Toml.Quote(text.Trim())));

    /// <summary>Saves a cloud provider's key in Credential Manager; the page clears its field after the call, and
    /// nothing here keeps the key.</summary>
    public bool SaveApiKey(string providerId, string key)
    {
        var control = "key." + AiValues.ProviderId(providerId);
        var saved = _ai.SetApiKey(AiValues.ProviderId(providerId), key);
        SetError(control, saved ? null : LastLine);
        Reload();
        return saved;
    }

    /// <summary>Deletes a cloud provider's key.</summary>
    public bool DeleteApiKey(string providerId)
    {
        var control = "key." + AiValues.ProviderId(providerId);
        var deleted = _ai.DeleteApiKey(AiValues.ProviderId(providerId));
        SetError(control, deleted ? null : LastLine);
        Reload();
        return deleted;
    }

    /// <summary>Probes installed local CLI agents and local HTTP servers (off the UI thread).</summary>
    public Task DetectCliProvidersAsync() => DetectLocalModelsAsync();

    /// <summary>Selects a local CLI agent as the active default provider in one click.</summary>
    public bool SelectCliProvider(string providerId) => SetDefaultProvider(providerId);

    /// <summary>Asks the local servers for their models (off the UI thread).</summary>
    public async Task DetectLocalModelsAsync()
    {
        if (IsDiscovering)
        {
            return;
        }
        IsDiscovering = true;
        DiscoveryLine = "Looking for local models…";
        RaiseChanged();
        try
        {
            _ = await _ai.DiscoverLocalModelsAsync().ConfigureAwait(true);
            DiscoveryLine = LastLine;
        }
        finally
        {
            IsDiscovering = false;
        }
        if (!Disposed)
        {
            Reload();
        }
    }

    /// <summary>Saves a custom command (a new one when <paramref name="id"/> is empty or built in).</summary>
    public bool SaveCommand(string id, string title, string prompt, string provider = "", string model = "", string temperature = "")
    {
        var typed = temperature.Trim();
        if ((typed.Length == 0 ? "" : AiValues.Temperature(typed)) is not { } temp)
        {
            SetError("commands", "A command's temperature is a number from 0 to 2, or empty for the default.");
            RaiseChanged();
            return false;
        }
        var saved = _ai.SaveCommand(new AiCommand
        {
            Id = id.StartsWith("builtin.", StringComparison.Ordinal) ? "" : id,
            Title = title,
            Prompt = prompt,
            Provider = provider.Length == 0 ? "" : AiValues.ProviderId(provider),
            Model = model,
            Temperature = temp,
        });
        SetError("commands", saved is null ? LastLine : null);
        Reload();
        return saved is not null;
    }

    /// <summary>Deletes a custom command; a built-in one stays.</summary>
    public bool DeleteCommand(string id)
    {
        if (id.StartsWith("builtin.", StringComparison.Ordinal))
        {
            SetError("commands", "Built-in commands cannot be deleted.");
            RaiseChanged();
            return false;
        }
        var deleted = _ai.DeleteCommand(id);
        SetError("commands", deleted ? null : LastLine);
        Reload();
        return deleted;
    }

    /// <summary>The custom commands as a JSON document, or null when the core refused.</summary>
    public string? ExportCommands()
    {
        var json = _ai.ExportCommands();
        SetError("transfer", json is null ? LastLine : null);
        RaiseChanged();
        return json;
    }

    /// <summary>Imports an exported document; how many commands it took, or null when it was not one.</summary>
    public int? ImportCommands(string json)
    {
        var count = _ai.ImportCommands(json);
        SetError("transfer", count is null ? "That file is not a Flash AI commands export." : null);
        Reload();
        return count;
    }

    /// <summary>Saves a memory.</summary>
    public bool AddMemory(string content)
    {
        if (content.Trim().Length == 0)
        {
            return false;
        }
        var added = _ai.AddMemory(content) is not null;
        SetError("memories", added ? null : LastLine);
        Reload();
        return added;
    }

    /// <summary>Deletes a memory.</summary>
    public bool DeleteMemory(string id)
    {
        var deleted = _ai.DeleteMemory(id);
        SetError("memories", deleted ? null : LastLine);
        Reload();
        return deleted;
    }

    /// <summary>Deletes every memory.</summary>
    public bool ClearMemories()
    {
        var cleared = _ai.ClearMemories();
        SetError("memories", cleared ? null : LastLine);
        Reload();
        return cleared;
    }

    private void WriteBool(string control, string key, bool on) => Write(control, () => Core.SetSetting(key, on ? "true" : "false"));

    // The page never reads a selection, pastes or captures the screen.
    private sealed class NoDesktop : IAiHost
    {
        public void ReadSelection(Action<string?> answer) => answer(null);

        public void Paste(string text, Action<string?> done) => done("Not available here");

        public void Copy(string text, Action<string?> done) => done("Not available here");

        public void CaptureScreen(Action<AiImage?> done) => done(null);
    }
}
