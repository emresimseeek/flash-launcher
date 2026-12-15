using System.Globalization;
using System.Text.Json.Serialization;

namespace Flash.Kit.AI;

/// <summary>One AI provider as the core reports it; <see cref="HasKey"/> says a key is saved, never what it is.</summary>
public sealed record AiProvider
{
    /// <summary>The settings id ("ollama", "lmstudio", "openai"…).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>What the user reads.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Whether it runs on this PC (no key, a loopback URL).</summary>
    [JsonPropertyName("is_local")]
    public bool IsLocal { get; set; }

    /// <summary>The base URL the core calls.</summary>
    [JsonPropertyName("base_url")]
    public string BaseUrl { get; set; } = "";

    /// <summary>Whether a key is saved (always true for a local or CLI provider).</summary>
    [JsonPropertyName("has_key")]
    public bool HasKey { get; set; }

    /// <summary>Whether this provider runs an installed local agent CLI (zero API key).</summary>
    [JsonPropertyName("is_cli")]
    public bool IsCli { get; set; }

    /// <summary>Whether the CLI binary was found on PATH or standard install directories.</summary>
    [JsonPropertyName("cli_installed")]
    public bool CliInstalled { get; set; }

    /// <summary>Detected CLI version string, or null when not installed or not yet probed.</summary>
    [JsonPropertyName("cli_version")]
    public string? CliVersion { get; set; }

    /// <summary>Whether the last probe (or, before one, the configuration) says it answers.</summary>
    [JsonPropertyName("reachable")]
    public bool Reachable { get; set; }

    /// <summary>The last probe's round trip in milliseconds, or null before one ran.</summary>
    [JsonPropertyName("latency_ms")]
    public ulong? LatencyMs { get; set; }

    /// <summary>How many models it serves, as last discovered or probed.</summary>
    [JsonPropertyName("model_count")]
    public int ModelCount { get; set; }

    /// <summary>Whether it takes tool calls (MCP).</summary>
    [JsonPropertyName("supports_tools")]
    public bool SupportsTools { get; set; }

    /// <summary>Whether it takes images.</summary>
    [JsonPropertyName("supports_vision")]
    public bool SupportsVision { get; set; }

    /// <summary>The last probe's error kind ("ok", "auth", "quota", "network", "config"), or null.</summary>
    [JsonPropertyName("last_error_kind")]
    public string? LastErrorKind { get; set; }

    /// <summary>The last probe's sanitized line, or null.</summary>
    [JsonPropertyName("last_message")]
    public string? LastMessage { get; set; }

    /// <summary>Whether it can answer now: a CLI that is installed, a local server that answered, the custom
    /// endpoint with an address, or a cloud provider with a key, each also reachable.</summary>
    [JsonIgnore]
    public bool IsReady => IsCli
        ? CliInstalled && Reachable
        : IsLocal
            ? Reachable
            : AiValues.ProviderId(Id) == AiValues.CustomOpenAi
                ? BaseUrl.Trim().Length > 0 && Reachable
                : HasKey && Reachable;
}

/// <summary>One model a provider serves.</summary>
public sealed record AiModel
{
    /// <summary>The id sent to the provider.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>What the pickers show.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>The provider as the core's model list spells it ("lm_studio"); see <see cref="ProviderId"/>.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>Whether it takes an image (<c>@screen</c>).</summary>
    [JsonPropertyName("supports_vision")]
    public bool SupportsVision { get; set; }

    /// <summary>Whether it takes tool calls (MCP).</summary>
    [JsonPropertyName("supports_tools")]
    public bool SupportsTools { get; set; } = true;

    /// <summary>Whether a local server reported it.</summary>
    [JsonPropertyName("local_discovered")]
    public bool LocalDiscovered { get; set; }

    /// <summary>The provider in the settings' spelling, which the provider list uses.</summary>
    [JsonIgnore]
    public string ProviderId => AiValues.ProviderId(Provider);
}

/// <summary>One pending MCP tool call waiting for explicit user Allow/Deny approval.</summary>
public sealed record AiPendingToolCall
{
    /// <summary>Unique call id echoed in <c>tool_approve</c>.</summary>
    [JsonPropertyName("call_id")]
    public string CallId { get; set; } = "";

    /// <summary>Owning MCP server name (e.g. "flash", "github").</summary>
    [JsonPropertyName("server")]
    public string Server { get; set; } = "";

    /// <summary>Unprefixed MCP tool name.</summary>
    [JsonPropertyName("tool")]
    public string Tool { get; set; } = "";

    /// <summary>Redacted, bounded JSON preview of arguments.</summary>
    [JsonPropertyName("arguments_preview")]
    public string ArgumentsPreview { get; set; } = "";

    /// <summary>True when the tool mutates or writes state.</summary>
    [JsonPropertyName("is_mutating")]
    public bool IsMutating { get; set; }

    /// <summary>True when the current <c>flash-ai</c> ACL permits this tool.</summary>
    [JsonPropertyName("acl_allowed")]
    public bool AclAllowed { get; set; } = true;
}

/// <summary>One completed, denied, or failed MCP tool call recorded on the stream.</summary>
public sealed record AiToolEvent
{
    /// <summary>Call identifier.</summary>
    [JsonPropertyName("call_id")]
    public string CallId { get; set; } = "";

    /// <summary>Owning MCP server name.</summary>
    [JsonPropertyName("server")]
    public string Server { get; set; } = "";

    /// <summary>Unprefixed MCP tool name.</summary>
    [JsonPropertyName("tool")]
    public string Tool { get; set; } = "";

    /// <summary>"completed", "denied", or "error".</summary>
    [JsonPropertyName("status")]
    public string Status { get; set; } = "";

    /// <summary>Short human-readable summary.</summary>
    [JsonPropertyName("summary")]
    public string Summary { get; set; } = "";

    /// <summary>Execution duration in milliseconds (0 when denied).</summary>
    [JsonPropertyName("duration_ms")]
    public ulong DurationMs { get; set; }
}

/// <summary>The current or last stream: a Quick AI answer, a chat turn or a command's result.</summary>
public sealed record AiStream
{
    /// <summary>No stream yet.</summary>
    public static AiStream Idle { get; } = new();

    /// <summary>The stream's number (0 when idle).</summary>
    [JsonPropertyName("stream_id")]
    public ulong StreamId { get; set; }

    /// <summary>"idle", "streaming", "done", "error" or "cancelled".</summary>
    [JsonPropertyName("status")]
    public string Status { get; set; } = AiValues.StatusIdle;

    /// <summary>"quick", "chat" or "command".</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = "quick";

    /// <summary>The chat of a chat turn.</summary>
    [JsonPropertyName("chat_id")]
    public string ChatId { get; set; } = "";

    /// <summary>The provider used.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>The model used.</summary>
    [JsonPropertyName("model")]
    public string Model { get; set; } = "";

    /// <summary>The prompt shown for it.</summary>
    [JsonPropertyName("prompt")]
    public string Prompt { get; set; } = "";

    /// <summary>The answer so far.</summary>
    [JsonPropertyName("text")]
    public string Text { get; set; } = "";

    /// <summary>Why it failed.</summary>
    [JsonPropertyName("error")]
    public string Error { get; set; } = "";

    /// <summary>The <c>@context</c> tags applied.</summary>
    [JsonPropertyName("context_tags")]
    public IReadOnlyList<string> ContextTags { get; set; } = [];

    /// <summary>Unix ms it started.</summary>
    [JsonPropertyName("started_at")]
    public long StartedAt { get; set; }

    /// <summary>Pending MCP tool calls awaiting explicit user approval.</summary>
    [JsonPropertyName("pending_tool_calls")]
    public IReadOnlyList<AiPendingToolCall> PendingToolCalls { get; set; } = [];

    /// <summary>Completed, denied, or failed MCP tool call pills for this turn.</summary>
    [JsonPropertyName("tool_events")]
    public IReadOnlyList<AiToolEvent> ToolEvents { get; set; } = [];

    /// <summary>Whether text is still arriving.</summary>
    [JsonIgnore]
    public bool IsStreaming => Status == AiValues.StatusStreaming;

    /// <summary>Whether the stream is paused awaiting user Allow/Deny approval for an MCP tool call.</summary>
    [JsonIgnore]
    public bool IsAwaitingToolApproval => Status == AiValues.StatusAwaitingToolApproval;

    /// <summary>Whether the stream is actively running or waiting on user tool approval.</summary>
    [JsonIgnore]
    public bool IsActive => IsStreaming || IsAwaitingToolApproval;

    /// <summary>Whether it ended (done, error or cancelled).</summary>
    [JsonIgnore]
    public bool IsFinished => Status is AiValues.StatusDone or AiValues.StatusError or AiValues.StatusCancelled;
}

/// <summary>How many of each thing the core keeps.</summary>
public sealed record AiCounts
{
    /// <summary>Chats not archived.</summary>
    [JsonPropertyName("chats")]
    public int Chats { get; set; }

    /// <summary>The user's own commands.</summary>
    [JsonPropertyName("custom_commands")]
    public int CustomCommands { get; set; }

    /// <summary>Saved memories.</summary>
    [JsonPropertyName("memories")]
    public int Memories { get; set; }

    /// <summary>Quick AI history entries.</summary>
    [JsonPropertyName("quick_history")]
    public int QuickHistory { get; set; }
}

/// <summary>The core's AI state: the <c>[ai]</c> settings, the providers and models, the stream and the counts.</summary>
public sealed record AiState
{
    /// <summary>The state before the core answered.</summary>
    public static AiState Empty { get; } = new();

    /// <summary>Whether Flash AI is on.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; } = true;

    /// <summary>The default provider id.</summary>
    [JsonPropertyName("default_provider")]
    public string DefaultProvider { get; set; } = "ollama";

    /// <summary>The default model id.</summary>
    [JsonPropertyName("default_model")]
    public string DefaultModel { get; set; } = "";

    /// <summary>Whether Tab on a typed root query opens Quick AI.</summary>
    [JsonPropertyName("quick_ai_tab")]
    public bool QuickAiTab { get; set; }

    /// <summary>The temperature as the core formats it ("0.7").</summary>
    [JsonPropertyName("temperature")]
    public string Temperature { get; set; } = "0.7";

    /// <summary>"low", "medium" or "high".</summary>
    [JsonPropertyName("reasoning_effort")]
    public string ReasoningEffort { get; set; } = "medium";

    /// <summary>The personal profile kept on this PC.</summary>
    [JsonPropertyName("profile")]
    public string Profile { get; set; } = "";

    /// <summary>Whether saved memories go into prompts.</summary>
    [JsonPropertyName("memory_enabled")]
    public bool MemoryEnabled { get; set; }

    /// <summary>The custom system instruction.</summary>
    [JsonPropertyName("system_prompt")]
    public string SystemPrompt { get; set; } = "";

    /// <summary>The provider a chat really uses when none is picked (the core's fallback when the default is
    /// the untouched local one that is not running).</summary>
    [JsonPropertyName("effective_default_provider")]
    public string EffectiveDefaultProvider { get; set; } = "";

    /// <summary>The model that goes with <see cref="EffectiveDefaultProvider"/>.</summary>
    [JsonPropertyName("effective_default_model")]
    public string EffectiveDefaultModel { get; set; } = "";

    /// <summary>The <c>[ai_routing]</c> preferences.</summary>
    [JsonPropertyName("routing")]
    public AiRoutingSettings Routing { get; set; } = new();

    /// <summary>Every stream that is still running or waiting on an approval, oldest first.</summary>
    [JsonPropertyName("active_streams")]
    public IReadOnlyList<AiStream> ActiveStreams { get; set; } = [];

    /// <summary>Every provider in the core's order.</summary>
    [JsonPropertyName("providers")]
    public IReadOnlyList<AiProvider> Providers { get; set; } = [];

    /// <summary>The starter catalogue plus what local servers reported.</summary>
    [JsonPropertyName("models")]
    public IReadOnlyList<AiModel> Models { get; set; } = [];

    /// <summary>The current or last stream.</summary>
    [JsonPropertyName("stream")]
    public AiStream Stream { get; set; } = AiStream.Idle;

    /// <summary>The counts.</summary>
    [JsonPropertyName("counts")]
    public AiCounts Counts { get; set; } = new();

    /// <summary>The provider with <paramref name="id"/>, or null.</summary>
    public AiProvider? ProviderOf(string id) => Providers.FirstOrDefault(p => p.Id == AiValues.ProviderId(id));

    /// <summary>The models one provider serves.</summary>
    public IReadOnlyList<AiModel> ModelsOf(string providerId) =>
        Models.Where(m => m.ProviderId == AiValues.ProviderId(providerId)).ToList();

    /// <summary>
    /// Everything but the stream, as one line: while an answer streams the core reports a change many times a
    /// second, and only a change of this line is worth redrawing a settings page for.
    /// </summary>
    public string ConfigFingerprint() => string.Join('\u001f',
        Enabled, DefaultProvider, DefaultModel, QuickAiTab, Temperature, ReasoningEffort, Profile, MemoryEnabled, SystemPrompt,
        EffectiveDefaultProvider, EffectiveDefaultModel, Routing.Fingerprint(),
        string.Join(',', Providers.Select(p =>
            $"{p.Id}:{p.Name}:{p.BaseUrl}:{p.HasKey}:{p.IsCli}:{p.CliInstalled}:{p.CliVersion}:{p.Reachable}:{p.LatencyMs}:{p.ModelCount}:{p.LastErrorKind}:{p.LastMessage}")),
        string.Join(',', Models.Select(m => $"{m.ProviderId}/{m.Id}/{m.LocalDiscovered}")),
        Counts.Chats, Counts.CustomCommands, Counts.Memories, Counts.QuickHistory);

    /// <summary>
    /// The models a picker may offer: only those of a ready provider (installed, running, or keyed), and for a
    /// local server that reported its own models, only those, never the starter catalogue's guesses.
    /// </summary>
    public IReadOnlyList<AiModel> UsableModels()
    {
        var ready = Providers.Where(p => p.IsReady).Select(p => AiValues.ProviderId(p.Id)).ToHashSet(StringComparer.Ordinal);
        var discoveredLocal = Providers
            .Where(p => p.IsReady && p.IsLocal)
            .Select(p => AiValues.ProviderId(p.Id))
            .Where(id => Models.Any(m => m.ProviderId == id && m.LocalDiscovered))
            .ToHashSet(StringComparer.Ordinal);
        return Models
            .Where(m => ready.Contains(m.ProviderId) && (!discoveredLocal.Contains(m.ProviderId) || m.LocalDiscovered))
            .ToList();
    }
}

/// <summary>One chat.</summary>
public sealed record AiChat
{
    /// <summary>The id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The title.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>The provider it uses.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>The model it uses.</summary>
    [JsonPropertyName("model")]
    public string Model { get; set; } = "";

    /// <summary>Whether it is pinned to the top.</summary>
    [JsonPropertyName("pinned")]
    public bool Pinned { get; set; }

    /// <summary>Whether it is archived.</summary>
    [JsonPropertyName("archived")]
    public bool Archived { get; set; }

    /// <summary>Whether read-only MCP tools run without asking in this chat (this session only).</summary>
    [JsonPropertyName("readonly_tools_allowed")]
    public bool ReadonlyToolsAllowed { get; set; }

    /// <summary>Unix ms created.</summary>
    [JsonPropertyName("created_at")]
    public long CreatedAt { get; set; }

    /// <summary>Unix ms last changed.</summary>
    [JsonPropertyName("updated_at")]
    public long UpdatedAt { get; set; }
}

/// <summary>One message of a chat.</summary>
public sealed record AiMessage
{
    /// <summary>The id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The chat.</summary>
    [JsonPropertyName("chat_id")]
    public string ChatId { get; set; } = "";

    /// <summary>"user" or "assistant".</summary>
    [JsonPropertyName("role")]
    public string Role { get; set; } = "";

    /// <summary>The Markdown text.</summary>
    [JsonPropertyName("content")]
    public string Content { get; set; } = "";

    /// <summary>The model that answered.</summary>
    [JsonPropertyName("model")]
    public string Model { get; set; } = "";

    /// <summary>The <c>@context</c> tags the user's message carried.</summary>
    [JsonPropertyName("context_tags")]
    public IReadOnlyList<string> ContextTags { get; set; } = [];

    /// <summary>The MCP tool calls the answer made, kept with it.</summary>
    [JsonPropertyName("tool_events")]
    public IReadOnlyList<AiToolEvent> ToolEvents { get; set; } = [];

    /// <summary>What the user attached (labels and sizes only).</summary>
    [JsonPropertyName("attachments")]
    public IReadOnlyList<AiAttachmentMeta> Attachments { get; set; } = [];

    /// <summary>Unix ms created.</summary>
    [JsonPropertyName("created_at")]
    public long CreatedAt { get; set; }

    /// <summary>Whether the user wrote it.</summary>
    [JsonIgnore]
    public bool IsUser => Role == "user";
}

/// <summary>A chat with its messages (<c>chat_get</c>).</summary>
public sealed record AiChatDetail
{
    /// <summary>The chat.</summary>
    [JsonPropertyName("chat")]
    public AiChat Chat { get; set; } = new();

    /// <summary>Its messages, oldest first.</summary>
    [JsonPropertyName("messages")]
    public IReadOnlyList<AiMessage> Messages { get; set; } = [];
}

/// <summary>One AI Command: a prompt template with <c>{selection}</c>, <c>{clipboard}</c> and <c>{argument}</c>.</summary>
public sealed record AiCommand
{
    /// <summary>The id; "builtin." ones cannot be changed or deleted.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The title.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>The prompt template.</summary>
    [JsonPropertyName("prompt")]
    public string Prompt { get; set; } = "";

    /// <summary>The icon key.</summary>
    [JsonPropertyName("icon")]
    public string Icon { get; set; } = "";

    /// <summary>A provider of its own, or empty for the default.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>A model of its own, or empty for the default.</summary>
    [JsonPropertyName("model")]
    public string Model { get; set; } = "";

    /// <summary>A temperature of its own, or empty for the default.</summary>
    [JsonPropertyName("temperature")]
    public string Temperature { get; set; } = "";

    /// <summary>The <c>/slash</c> name typed to run it, without the slash.</summary>
    [JsonPropertyName("slug")]
    public string Slug { get; set; } = "";

    /// <summary>Where its answer goes: "inline", "replace" or "chat".</summary>
    [JsonPropertyName("output_mode")]
    public string OutputMode { get; set; } = AiValues.OutputInline;

    /// <summary>Whether Flash ships it.</summary>
    [JsonPropertyName("is_builtin")]
    public bool IsBuiltin { get; set; }

    /// <summary>Unix ms last saved.</summary>
    [JsonPropertyName("updated_at")]
    public long UpdatedAt { get; set; }
}

/// <summary>One saved memory.</summary>
public sealed record AiMemory
{
    /// <summary>The id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The text.</summary>
    [JsonPropertyName("content")]
    public string Content { get; set; } = "";

    /// <summary>Unix ms created.</summary>
    [JsonPropertyName("created_at")]
    public long CreatedAt { get; set; }
}

/// <summary>One Quick AI exchange kept in the history.</summary>
public sealed record AiQuickHistoryItem
{
    /// <summary>The id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The prompt.</summary>
    [JsonPropertyName("prompt")]
    public string Prompt { get; set; } = "";

    /// <summary>The answer.</summary>
    [JsonPropertyName("response")]
    public string Response { get; set; } = "";

    /// <summary>The provider.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>The model.</summary>
    [JsonPropertyName("model")]
    public string Model { get; set; } = "";

    /// <summary>Unix ms created.</summary>
    [JsonPropertyName("created_at")]
    public long CreatedAt { get; set; }
}

/// <summary>What a local model search found.</summary>
public sealed record AiDiscovery
{
    /// <summary>The local providers that answered with at least one model.</summary>
    [JsonPropertyName("reachable")]
    public IReadOnlyList<string> Reachable { get; set; } = [];

    /// <summary>Every model now known.</summary>
    [JsonPropertyName("models")]
    public IReadOnlyList<AiModel> Models { get; set; } = [];

    /// <summary>Updated provider statuses including probed CLI versions.</summary>
    [JsonPropertyName("providers")]
    public IReadOnlyList<AiProvider> Providers { get; set; } = [];

    /// <summary>How many of <see cref="Models"/> a local server reported.</summary>
    [JsonIgnore]
    public int LocalCount => Models.Count(m => m.LocalDiscovered);
}

/// <summary>The <c>@context</c> tags a prompt resolved to.</summary>
public sealed record AiResolvedContext
{
    /// <summary>The tags found or asked for.</summary>
    [JsonPropertyName("tags")]
    public IReadOnlyList<string> Tags { get; set; } = [];

    /// <summary>Whether the prompt names <c>@screen</c>.</summary>
    [JsonPropertyName("wants_screen")]
    public bool WantsScreen { get; set; }

    /// <summary>Whether the prompt or chips request <c>@mcp</c> tools.</summary>
    [JsonPropertyName("wants_mcp")]
    public bool WantsMcp { get; set; }

    /// <summary>Optional server filter when the user typed <c>@mcp:&lt;server&gt;</c>.</summary>
    [JsonPropertyName("mcp_server_filter")]
    public string? McpServerFilter { get; set; }
}

/// <summary>A screenshot for a vision model, as base64 PNG.</summary>
/// <param name="Base64">The image bytes in base64.</param>
/// <param name="Mime">Its media type.</param>
public sealed record AiImage(string Base64, string Mime = "image/png");

/// <summary>A Quick AI or chat request.</summary>
public sealed record AiAsk
{
    /// <summary>The prompt (empty for a command).</summary>
    public string Prompt { get; set; } = "";

    /// <summary>An AI Command to run instead of a free prompt.</summary>
    public string CommandId { get; set; } = "";

    /// <summary>The selected text the command works on; empty lets the core read it.</summary>
    public string Selection { get; set; } = "";

    /// <summary>The command's <c>{argument}</c>.</summary>
    public string Argument { get; set; } = "";

    /// <summary>A provider for this request only.</summary>
    public string Provider { get; set; } = "";

    /// <summary>A model for this request only.</summary>
    public string Model { get; set; } = "";

    /// <summary><c>@context</c> tags chosen with chips, on top of those typed.</summary>
    public IReadOnlyList<string> ContextTags { get; set; } = [];

    /// <summary>A screenshot for <c>@screen</c>.</summary>
    public AiImage? Image { get; set; }

    /// <summary>Files, pasted images and text the user attached.</summary>
    public IReadOnlyList<AiAttachment> Attachments { get; set; } = [];

    /// <summary>The MCP servers whose tools may be offered (empty for all).</summary>
    public IReadOnlyList<string> McpServers { get; set; } = [];

    /// <summary>Whether MCP tools are offered; null lets the core decide from <c>@mcp</c>.</summary>
    public bool? UseMcp { get; set; }

    /// <summary>The app that was in front, for <c>@window</c>.</summary>
    public string FrontApp { get; set; } = "";

    /// <summary>Its window title, for <c>@window</c>.</summary>
    public string WindowTitle { get; set; } = "";
}

/// <summary>The core's strings and the user's words for them, and the checks the settings page makes first.</summary>
public static class AiValues
{
    /// <summary>No stream.</summary>
    public const string StatusIdle = "idle";

    /// <summary>Text is arriving.</summary>
    public const string StatusStreaming = "streaming";

    /// <summary>Paused awaiting explicit user Allow/Deny decision on pending MCP tool calls.</summary>
    public const string StatusAwaitingToolApproval = "awaiting_tool_approval";

    /// <summary>The answer is complete.</summary>
    public const string StatusDone = "done";

    /// <summary>The provider failed.</summary>
    public const string StatusError = "error";

    /// <summary>The user stopped it.</summary>
    public const string StatusCancelled = "cancelled";

    /// <summary>The settings id of the custom OpenAI-compatible endpoint.</summary>
    public const string CustomOpenAi = "custom_openai";

    /// <summary>A command's answer shows where it was asked.</summary>
    public const string OutputInline = "inline";

    /// <summary>A command's answer replaces the selection.</summary>
    public const string OutputReplace = "replace";

    /// <summary>A command's answer opens in AI Chat.</summary>
    public const string OutputChat = "chat";

    /// <summary>The highest temperature the core takes.</summary>
    public const double MaxTemperature = 2.0;

    /// <summary>The <c>@context</c> chips, in the core's order.</summary>
    public static IReadOnlyList<string> ContextTags { get; } = ["@clipboard", "@selection", "@window", "@notes", "@calendar", "@files", "@screen", "@mcp"];

    /// <summary>The reasoning efforts in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> ReasoningEfforts { get; } = [("low", "Low"), ("medium", "Medium"), ("high", "High")];

    /// <summary>The output modes in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> OutputModes { get; } =
        [(OutputInline, "Show Inline"), (OutputReplace, "Replace Selection"), (OutputChat, "Open in Chat")];

    /// <summary>The settings key of a local provider's URL, or null for a cloud one.</summary>
    public static string? UrlKey(string providerId) => ProviderId(providerId) switch
    {
        "ollama" => "ai.ollama_url",
        "lmstudio" => "ai.lmstudio_url",
        "mlx" => "ai.mlx_url",
        _ => null,
    };

    /// <summary>
    /// A provider in the settings' spelling: preserves <c>claude_cli</c>, <c>codex_cli</c>, and <c>agy_cli</c>,
    /// and the custom endpoint's <c>custom_openai</c>.
    /// </summary>
    public static string ProviderId(string raw)
    {
        var normalized = raw.Trim().Replace('-', '_').ToLowerInvariant();
        return normalized switch
        {
            "claude_cli" or "claudecli" or "claude_code" => "claude_cli",
            "codex_cli" or "codexcli" or "codex" => "codex_cli",
            "agy_cli" or "agycli" or "agy" => "agy_cli",
            "custom_openai" or "customopenai" or "custom_open_ai" or "custom" => CustomOpenAi,
            "lm_studio" => "lmstudio",
            "open_ai" => "openai",
            "open_router" => "openrouter",
            _ => normalized.Replace("_", "", StringComparison.Ordinal),
        };
    }

    /// <summary>Friendly display name for a local CLI agent provider id.</summary>
    public static string CliDisplayName(string providerId, string? fallback = null) => ProviderId(providerId) switch
    {
        "claude_cli" => "Claude Code",
        "codex_cli" => "Codex",
        "agy_cli" => "AGY",
        _ => fallback is { Length: > 0 } name ? name : providerId,
    };

    /// <summary>What a provider is called in pickers and cards.</summary>
    public static string DisplayName(AiProvider provider)
    {
        ArgumentNullException.ThrowIfNull(provider);
        return provider.IsCli ? CliDisplayName(provider.Id, provider.Name) : provider.Name.Length > 0 ? provider.Name : provider.Id;
    }

    /// <summary>Whether <paramref name="providerId"/> is one of the built-in local CLI agents.</summary>
    public static bool IsCliProvider(string providerId) =>
        ProviderId(providerId) is "claude_cli" or "codex_cli" or "agy_cli";

    /// <summary>A temperature the user typed, in the core's form ("0.7"), or null when it is not 0 to 2.</summary>
    public static string? Temperature(string typed)
    {
        var text = typed.Trim().Replace(',', '.');
        if (!double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var value)
            || double.IsNaN(value) || value < 0 || value > MaxTemperature)
        {
            return null;
        }
        return value.ToString("0.0#", CultureInfo.InvariantCulture);
    }

    /// <summary>Whether <paramref name="url"/> is an http(s) address on this PC, as the core requires of a local server.</summary>
    public static bool IsLoopbackUrl(string url) =>
        Uri.TryCreate(url.Trim(), UriKind.Absolute, out var uri)
        && (uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeHttps)
        && (uri.IsLoopback || string.Equals(uri.Host, "localhost", StringComparison.OrdinalIgnoreCase));

    /// <summary>Whether <paramref name="url"/> may be the custom endpoint: empty (cleared) or an https address of a
    /// real host, never one on this PC.</summary>
    public static bool IsValidCustomOpenAiUrl(string url)
    {
        var trimmed = url.Trim();
        if (trimmed.Length == 0)
        {
            return true;
        }
        return Uri.TryCreate(trimmed, UriKind.Absolute, out var uri)
            && uri.Scheme == Uri.UriSchemeHttps
            && uri.Host.Length > 0
            && !uri.IsLoopback
            && !string.Equals(uri.Host, "localhost", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>A <c>/slash</c> name as the core keeps it: no slash, lower case, letters, digits, '-' and '_',
    /// at most 32 characters.</summary>
    public static string Slug(string typed)
    {
        var chars = typed.Trim().TrimStart('/')
            .Where(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_')
            .Take(32)
            .ToArray();
        return new string(chars).ToLowerInvariant();
    }

    /// <summary>An output mode as the core keeps it ("inline" for anything else).</summary>
    public static string OutputMode(string raw) => raw.Trim().ToLowerInvariant() switch
    {
        OutputReplace => OutputReplace,
        OutputChat => OutputChat,
        _ => OutputInline,
    };

    /// <summary>The built-in AI Command a launcher command runs, or null for one that opens a window.</summary>
    public static string? BuiltinCommandFor(string flashCommand) => flashCommand switch
    {
        "ai_improve_writing" => "builtin.improve_writing",
        "ai_summarize" => "builtin.summarize",
        "ai_explain" => "builtin.explain_simply",
        "ai_find_bugs" => "builtin.find_bugs",
        "ai_quick_fix" => "builtin.fix_spelling",
        "ai_translate" => "builtin.translate",
        "ai_professional_tone" => "builtin.professional_tone",
        "ai_friendly_tone" => "builtin.friendly_tone",
        "ai_make_concise" => "builtin.make_concise",
        _ => null,
    };

    /// <summary>The id of the launcher command a preset's hotkey binds to (a built-in's own command, else its
    /// custom entry); the core's command list gives the item key that ends with it.</summary>
    public static string HotkeyCommand(string commandId) => commandId switch
    {
        "builtin.improve_writing" => "ai.improve_writing",
        "builtin.fix_spelling" => "ai.quick_fix",
        "builtin.make_concise" => "ai.make_concise",
        "builtin.explain_simply" => "ai.explain",
        "builtin.professional_tone" => "ai.professional_tone",
        "builtin.friendly_tone" => "ai.friendly_tone",
        "builtin.find_bugs" => "ai.find_bugs",
        "builtin.summarize" => "ai.summarize",
        "builtin.translate" => "ai.translate",
        _ => $"ai.custom.{commandId}",
    };

    /// <summary>The longest edge of a screenshot sent to a vision model: larger ones cost tokens and megabytes of
    /// base64 for no gain, as the providers scale them down to about this anyway.</summary>
    public const int MaxScreenEdge = 1568;

    /// <summary>The size a <paramref name="width"/> × <paramref name="height"/> screenshot is sent at: unchanged when
    /// it fits, else scaled to <see cref="MaxScreenEdge"/> on its longer edge, keeping its shape.</summary>
    public static (int Width, int Height) FitScreen(int width, int height)
    {
        var longest = Math.Max(width, height);
        if (longest <= MaxScreenEdge || longest <= 0)
        {
            return (width, height);
        }
        var factor = (double)MaxScreenEdge / longest;
        return (Math.Max(1, (int)Math.Round(width * factor)), Math.Max(1, (int)Math.Round(height * factor)));
    }

    /// <summary>Whether <paramref name="prompt"/> mentions <paramref name="tag"/> as the core reads one: not inside a
    /// word or an address ("mail@notes.com" and "@screenshot" are not mentions).</summary>
    public static bool Mentions(string prompt, string tag)
    {
        var at = 0;
        while ((at = prompt.IndexOf(tag, at, StringComparison.OrdinalIgnoreCase)) >= 0)
        {
            var end = at + tag.Length;
            var leftOk = at == 0 || !char.IsAsciiLetterOrDigit(prompt[at - 1]);
            var rightOk = end >= prompt.Length || !(char.IsAsciiLetterOrDigit(prompt[end]) || prompt[end] == '_');
            if (leftOk && rightOk)
            {
                return true;
            }
            at = end;
        }
        return false;
    }

    /// <summary>What a stream's status line reads.</summary>
    public static string StatusLine(AiStream stream) => stream.Status switch
    {
        StatusStreaming => "Answering…",
        StatusAwaitingToolApproval => "Waiting for MCP tool approval…",
        StatusDone => "Done",
        StatusError => stream.Error.Length > 0 ? stream.Error : "The model did not answer",
        StatusCancelled => "Stopped",
        _ => "",
    };

    /// <summary>What a probe result says on a provider card: the latency when it answered, else its error kind.</summary>
    public static string ProbeLine(ProviderTestResult result)
    {
        ArgumentNullException.ThrowIfNull(result);
        if (result.Ok)
        {
            return result.ModelCount > 0
                ? $"Connected · {result.LatencyMs} ms · {result.ModelCount} model{(result.ModelCount == 1 ? "" : "s")}"
                : $"Connected · {result.LatencyMs} ms";
        }
        return ErrorKindLabel(result.ErrorKind);
    }

    /// <summary>The short badge for a probe's error kind.</summary>
    public static string ErrorKindLabel(string? kind) => kind switch
    {
        "auth" => "Key rejected",
        "quota" => "Rate limited",
        "config" => "Not configured",
        "network" => "Unreachable",
        "ok" => "Connected",
        _ => "Not tested",
    };
}
