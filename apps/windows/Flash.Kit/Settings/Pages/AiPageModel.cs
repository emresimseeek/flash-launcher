using Flash.Kit.AI;
using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings › AI in four tabs. Providers &amp; Models: every provider with its live status (local servers and CLI
/// agents are probed when the page opens), Test Connection with its latency or error kind, Fetch Models, the
/// custom OpenAI-compatible endpoint, the cloud keys (kept in Credential Manager by the core; a typed key is
/// handed over once and never held here) and the chat and Quick AI routes over usable models only. Presets &amp;
/// Commands: the built-in and custom presets with their provider, model, slug, output mode and hotkey, and
/// file import/export. Shortcuts &amp; Behavior: the launcher's Tab and <c>? </c>, inline or floating Quick AI,
/// the selection copy fallback and the chat and MCP behaviour. Personalization: the profile and instruction
/// (saved a moment after typing stops), the opt-in memories and the history. Settings writes go through the
/// core, which checks them. Prompts, profile text and memories are the user's and are never logged.
/// </summary>
public sealed partial class AiPageModel : PageModel
{
    /// <summary>The sections whose change reloads this model (an AiChanged event reloads "ai" too, when more than
    /// the stream changed).</summary>
    public static IReadOnlyList<string> Sections { get; } = ["ai", "ai_routing", "text"];

    /// <summary>The settings key of the selection's copy fallback.</summary>
    public const string CopyFallbackKey = "text.copy_fallback";

    private readonly AiController _ai;
    private readonly SettingsServices? _services;
    private readonly IUiTimers? _timers;
    private readonly Dictionary<string, ProviderTestResult> _tests = new(StringComparer.Ordinal);
    private readonly HashSet<string> _busy = new(StringComparer.Ordinal);
    private string _fingerprint = "";
    private bool _probed;

    /// <summary>A model over the core.</summary>
    /// <param name="core">The core.</param>
    /// <param name="services">The hotkey checks a preset's binding needs; without them hotkeys are read-only.</param>
    /// <param name="timers">The UI timers the profile's delayed save runs on; without them it saves at once.</param>
    public AiPageModel(ICoreClient core, SettingsServices? services = null, IUiTimers? timers = null) : base(core)
    {
        _services = services;
        _timers = timers;
        _ai = new AiController(new CoreAi(core), new NoDesktop(), line => LastLine = line);
    }

    /// <summary>The state now (settings, providers, models, counts).</summary>
    public AiState State { get; private set; } = AiState.Empty;

    /// <summary>The <c>[ai_routing]</c> preferences now.</summary>
    public AiRoutingSettings Routing => State.Routing;

    /// <summary>Installed/available local agent CLIs (zero API key).</summary>
    public IReadOnlyList<AiProvider> CliProviders => State.Providers.Where(p => p.IsCli).ToList();

    /// <summary>The local HTTP model servers that run on this PC.</summary>
    public IReadOnlyList<AiProvider> LocalProviders => State.Providers.Where(p => p.IsLocal && !p.IsCli).ToList();

    /// <summary>The cloud providers that need an API key (the custom endpoint has its own card).</summary>
    public IReadOnlyList<AiProvider> CloudProviders =>
        State.Providers.Where(p => !p.IsLocal && !p.IsCli && AiValues.ProviderId(p.Id) != AiValues.CustomOpenAi).ToList();

    /// <summary>The custom OpenAI-compatible endpoint, when the core lists it.</summary>
    public AiProvider? CustomProvider => State.ProviderOf(AiValues.CustomOpenAi);

    /// <summary>The providers that can answer now.</summary>
    public IReadOnlyList<AiProvider> ReadyProviders => State.Providers.Where(p => p.IsReady).ToList();

    /// <summary>The models a route picker offers: only those of ready providers.</summary>
    public IReadOnlyList<AiModel> UsableModels => State.UsableModels();

    /// <summary>The default provider's models.</summary>
    public IReadOnlyList<AiModel> DefaultProviderModels => ModelsOf(State.DefaultProvider);

    /// <summary>The built-in AI Commands.</summary>
    public IReadOnlyList<AiCommand> BuiltinCommands { get; private set; } = [];

    /// <summary>The user's own AI Commands.</summary>
    public IReadOnlyList<AiCommand> CustomCommands { get; private set; } = [];

    /// <summary>The saved memories, newest first.</summary>
    public IReadOnlyList<AiMemory> Memories { get; private set; } = [];

    /// <summary>Whether a selection an app does not share is copied with Ctrl+C instead (restoring the clipboard).</summary>
    public bool CopyFallback { get; private set; }

    /// <summary>The last line a command gave (a refusal, a found count).</summary>
    public string? LastLine { get; private set; }

    /// <summary>The discovery's line, or null before one ran.</summary>
    public string? DiscoveryLine { get; private set; }

    /// <summary>Whether a discovery runs.</summary>
    public bool IsDiscovering { get; private set; }

    /// <summary>The models of one provider; a local server that reported its own lists only those.</summary>
    public IReadOnlyList<AiModel> ModelsOf(string providerId)
    {
        var models = State.ModelsOf(providerId);
        var provider = State.ProviderOf(providerId);
        if (provider is { IsLocal: true } && models.Any(m => m.LocalDiscovered))
        {
            return models.Where(m => m.LocalDiscovered).ToList();
        }
        return models;
    }

    /// <summary>The last Test Connection result of a provider, or null.</summary>
    public ProviderTestResult? TestResultOf(string providerId) => _tests.GetValueOrDefault(AiValues.ProviderId(providerId));

    /// <summary>Whether a test or fetch of <paramref name="providerId"/> runs now.</summary>
    public bool IsBusy(string providerId) => _busy.Contains(AiValues.ProviderId(providerId));

    /// <summary>What a provider's card says about it: a fresh test, the last probe, or its configuration.</summary>
    public string StatusLineOf(AiProvider provider)
    {
        ArgumentNullException.ThrowIfNull(provider);
        if (TestResultOf(provider.Id) is { } test)
        {
            return AiValues.ProbeLine(test);
        }
        if (provider.IsCli)
        {
            return provider.CliInstalled
                ? string.IsNullOrWhiteSpace(provider.CliVersion) ? "Installed" : $"Installed · {provider.CliVersion}"
                : "Not installed";
        }
        if (provider.LastErrorKind is { } kind && kind != "ok")
        {
            return AiValues.ErrorKindLabel(kind);
        }
        if (provider.IsReady)
        {
            return provider.LatencyMs is { } ms
                ? $"Ready · {ms} ms · {provider.ModelCount} model{(provider.ModelCount == 1 ? "" : "s")}"
                : provider.ModelCount > 0 ? $"Ready · {provider.ModelCount} model{(provider.ModelCount == 1 ? "" : "s")}" : "Ready";
        }
        return provider.IsLocal ? "Not running" : AiValues.ProviderId(provider.Id) == AiValues.CustomOpenAi ? "No endpoint" : "No key";
    }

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
        CopyFallback = Read(CopyFallbackKey) is { } fallback && fallback.Trim() == "true";
        ReloadHotkeys();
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

    /// <summary>
    /// The page opened: the local servers and CLI agents are probed once (no network beyond this PC), so their
    /// status dots are live without a click. Cloud providers are probed only on Test Connection.
    /// </summary>
    public async Task ProbeOnOpenAsync()
    {
        if (_probed)
        {
            return;
        }
        _probed = true;
        await DetectLocalModelsAsync().ConfigureAwait(true);
    }

    /// <summary>Tests one provider's connection; the card shows the latency or the kind of failure.</summary>
    public async Task<ProviderTestResult?> TestProviderAsync(string providerId)
    {
        var id = AiValues.ProviderId(providerId);
        if (!_busy.Add(id))
        {
            return null;
        }
        SetError("test." + id, null);
        RaiseChanged();
        ProviderTestResult? result;
        try
        {
            result = await _ai.TestProviderAsync(id).ConfigureAwait(true);
        }
        finally
        {
            _ = _busy.Remove(id);
        }
        if (result is null)
        {
            SetError("test." + id, LastLine);
        }
        else
        {
            _tests[id] = result;
        }
        if (!Disposed)
        {
            Reload();
        }
        return result;
    }

    /// <summary>Fetches one provider's models live (every configured one when empty).</summary>
    public async Task<AiFetchModelsReply?> FetchModelsAsync(string providerId = "")
    {
        var id = providerId.Length == 0 ? "*" : AiValues.ProviderId(providerId);
        if (!_busy.Add(id))
        {
            return null;
        }
        RaiseChanged();
        AiFetchModelsReply? reply;
        try
        {
            reply = await _ai.FetchModelsAsync(id == "*" ? "" : id).ConfigureAwait(true);
        }
        finally
        {
            _ = _busy.Remove(id);
        }
        SetError("fetch." + id, reply is null ? LastLine : reply.Errors.FirstOrDefault()?.Error);
        if (!Disposed)
        {
            Reload();
        }
        return reply;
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

    /// <summary>Saves a cloud provider's key in Credential Manager; the page clears its field after the call, and
    /// nothing here keeps the key.</summary>
    public bool SaveApiKey(string providerId, string key)
    {
        var control = "key." + AiValues.ProviderId(providerId);
        var saved = _ai.SetApiKey(AiValues.ProviderId(providerId), key);
        SetError(control, saved ? null : LastLine);
        _ = _tests.Remove(AiValues.ProviderId(providerId));
        Reload();
        return saved;
    }

    /// <summary>Deletes a cloud provider's key.</summary>
    public bool DeleteApiKey(string providerId)
    {
        var control = "key." + AiValues.ProviderId(providerId);
        var deleted = _ai.DeleteApiKey(AiValues.ProviderId(providerId));
        SetError(control, deleted ? null : LastLine);
        _ = _tests.Remove(AiValues.ProviderId(providerId));
        Reload();
        return deleted;
    }

    /// <inheritdoc />
    protected override void Released() => FlushDrafts();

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
