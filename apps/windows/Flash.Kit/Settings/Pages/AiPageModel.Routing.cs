using Flash.Kit.AI;

namespace Flash.Kit.Settings.Pages;

/// <summary>The general switches, the chat and Quick AI routes, the endpoints, the launcher and chat behaviour,
/// and the profile and instruction with their delayed save.</summary>
public sealed partial class AiPageModel
{
    /// <summary>How long after the last keystroke the profile or the instruction is saved.</summary>
    public static readonly TimeSpan AutoSaveDelay = TimeSpan.FromMilliseconds(800);

    private string? _profileDraft;
    private string? _systemDraft;
    private IDisposable? _autoSave;

    /// <summary>The field that was saved last ("profile" or "system"), for its Saved badge; null before one.</summary>
    public string? SavedField { get; private set; }

    /// <summary>Whether a profile or instruction edit waits to be saved.</summary>
    public bool HasPendingDraft => _profileDraft is not null || _systemDraft is not null;

    /// <summary>Turns Flash AI on or off.</summary>
    public void SetEnabled(bool on) => WriteBool("enabled", "ai.enabled", on);

    /// <summary>Lets Tab on a typed root query open Quick AI instead of the clipboard history.</summary>
    public void SetQuickAiTab(bool on) => WriteBool("tab", "ai.quick_ai_tab", on);

    /// <summary>Lets saved memories go into prompts.</summary>
    public void SetMemoryEnabled(bool on) => WriteBool("memory", "ai.memory_enabled", on);

    /// <summary>Lets <c>? </c> in the launcher ask the AI.</summary>
    public void SetQuickPrefixEnabled(bool on) => WriteBool("prefix", "ai_routing.quick_prefix_enabled", on);

    /// <summary>Answers Quick AI inside the launcher (on) or in its own floating window (off).</summary>
    public void SetQuickInlineMode(bool on) => WriteBool("inline", "ai_routing.quick_inline_mode", on);

    /// <summary>Keeps AI Chat above other windows.</summary>
    public void SetChatPinned(bool on) => WriteBool("pinned", "ai_routing.chat_pinned", on);

    /// <summary>Enter sends in AI Chat (on) or Ctrl+Enter does (off).</summary>
    public void SetChatSendOnEnter(bool on) => WriteBool("send", "ai_routing.chat_send_on_enter", on);

    /// <summary>Offers connected MCP tools in AI Chat without <c>@mcp</c>.</summary>
    public void SetAutoMcpTools(bool on) => WriteBool("mcp-auto", "ai_routing.auto_mcp_tools", on);

    /// <summary>Lets read-only MCP tools run without asking during a chat (mutating ones always ask).</summary>
    public void SetMcpAllowReadonlySession(bool on) => WriteBool("mcp-readonly", "ai_routing.mcp_allow_readonly_session", on);

    /// <summary>Copies a selection with Ctrl+C when an app does not share it (the clipboard is put back).</summary>
    public void SetCopyFallback(bool on) => WriteBool("copy-fallback", CopyFallbackKey, on);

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
        var models = ModelsOf(provider.Id);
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

    /// <summary>Sets the chat route in one write: the provider and its model.</summary>
    public bool SetChatRoute(string providerId, string model)
    {
        var id = AiValues.ProviderId(providerId);
        if (State.ProviderOf(id) is null || model.Trim().Length == 0)
        {
            SetError("chat-route", "Pick a model of a ready provider.");
            RaiseChanged();
            return false;
        }
        return Write("chat-route", () =>
        {
            Core.SetSetting("ai.default_provider", Toml.Quote(id));
            Core.SetSetting("ai.default_model", Toml.Quote(model.Trim()));
        });
    }

    /// <summary>Sets the Quick AI route; an empty provider makes Quick AI follow the chat route.</summary>
    public bool SetQuickRoute(string providerId, string model)
    {
        var id = providerId.Trim().Length == 0 ? "" : AiValues.ProviderId(providerId);
        if (id.Length > 0 && State.ProviderOf(id) is null)
        {
            SetError("quick-route", "Pick a model of a ready provider.");
            RaiseChanged();
            return false;
        }
        var modelId = id.Length == 0 ? "" : model.Trim();
        return Write("quick-route", () =>
        {
            Core.SetSetting("ai_routing.quick_provider", Toml.Quote(id));
            Core.SetSetting("ai_routing.quick_model", Toml.Quote(modelId));
        });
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

    /// <summary>Saves the custom OpenAI-compatible endpoint: a name (blank keeps the default) and an https address of
    /// a real host, or empty to clear it. Its key is saved like any other provider's.</summary>
    public bool SaveCustomOpenAi(string name, string url)
    {
        var trimmedUrl = url.Trim().TrimEnd('/');
        if (!AiValues.IsValidCustomOpenAiUrl(trimmedUrl))
        {
            SetError("custom", "Use an https address of the service, like https://api.example.com/v1.");
            RaiseChanged();
            return false;
        }
        var trimmedName = name.Trim().Length == 0 ? "Custom OpenAI" : name.Trim();
        _ = _tests.Remove(AiValues.CustomOpenAi);
        return Write("custom", () =>
        {
            Core.SetSetting("ai_routing.custom_openai_name", Toml.Quote(trimmedName));
            Core.SetSetting("ai_routing.custom_openai_url", Toml.Quote(trimmedUrl));
        });
    }

    /// <summary>Sets the personal profile (kept on this PC) at once.</summary>
    public bool SetProfile(string text)
    {
        _profileDraft = null;
        var saved = Write("profile", () => Core.SetSetting("ai.profile", Toml.Quote(text.Trim())));
        SavedField = saved ? "profile" : SavedField;
        return saved;
    }

    /// <summary>Sets the custom system instruction at once.</summary>
    public bool SetSystemPrompt(string text)
    {
        _systemDraft = null;
        var saved = Write("system", () => Core.SetSetting("ai.system_prompt", Toml.Quote(text.Trim())));
        SavedField = saved ? "system" : SavedField;
        return saved;
    }

    /// <summary>The profile was typed: it is saved <see cref="AutoSaveDelay"/> after the last keystroke.</summary>
    public void EditProfile(string text)
    {
        SavedField = SavedField == "profile" ? null : SavedField;
        _profileDraft = text;
        ScheduleAutoSave();
    }

    /// <summary>The instruction was typed: it is saved <see cref="AutoSaveDelay"/> after the last keystroke.</summary>
    public void EditSystemPrompt(string text)
    {
        SavedField = SavedField == "system" ? null : SavedField;
        _systemDraft = text;
        ScheduleAutoSave();
    }

    /// <summary>Saves whatever edit waits (the timer fired, or the page closes).</summary>
    public void FlushDrafts()
    {
        _autoSave?.Dispose();
        _autoSave = null;
        if (_profileDraft is { } profile && profile.Trim() != State.Profile.Trim())
        {
            _ = SetProfile(profile);
        }
        _profileDraft = null;
        if (_systemDraft is { } system && system.Trim() != State.SystemPrompt.Trim())
        {
            _ = SetSystemPrompt(system);
        }
        _systemDraft = null;
    }

    private void ScheduleAutoSave()
    {
        _autoSave?.Dispose();
        if (_timers is null)
        {
            FlushDrafts();
            return;
        }
        _autoSave = _timers.Once(AutoSaveDelay, FlushDrafts);
    }
}
