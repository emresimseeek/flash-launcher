using System.Text.Json.Serialization;

namespace Flash.Kit.AI;

/// <summary>What the user decided about one pending MCP tool call.</summary>
public enum AiToolDecision
{
    /// <summary>Run it this once.</summary>
    Allow,

    /// <summary>Run it, and every read-only tool of this chat from now on without asking.</summary>
    AllowReadOnlySession,

    /// <summary>Do not run it; the model is told.</summary>
    Deny,
}

/// <summary>The <c>[ai_routing]</c> preferences: the Quick AI route, the launcher's <c>? </c> prefix and inline
/// mode, the custom endpoint, and the chat and MCP behaviour.</summary>
public sealed record AiRoutingSettings
{
    /// <summary>The provider Quick AI and Selection AI use, or empty for the chat default.</summary>
    [JsonPropertyName("quick_provider")]
    public string QuickProvider { get; set; } = "";

    /// <summary>The model that goes with <see cref="QuickProvider"/>, or empty for its first one.</summary>
    [JsonPropertyName("quick_model")]
    public string QuickModel { get; set; } = "";

    /// <summary>Whether typing <c>? </c> in the launcher asks the AI.</summary>
    [JsonPropertyName("quick_prefix_enabled")]
    public bool QuickPrefixEnabled { get; set; } = true;

    /// <summary>Whether Quick AI answers inside the launcher instead of its own window.</summary>
    [JsonPropertyName("quick_inline_mode")]
    public bool QuickInlineMode { get; set; } = true;

    /// <summary>What the custom endpoint is called.</summary>
    [JsonPropertyName("custom_openai_name")]
    public string CustomOpenAiName { get; set; } = "Custom OpenAI";

    /// <summary>The custom endpoint's https address, or empty.</summary>
    [JsonPropertyName("custom_openai_url")]
    public string CustomOpenAiUrl { get; set; } = "";

    /// <summary>Whether AI Chat stays above other windows.</summary>
    [JsonPropertyName("chat_pinned")]
    public bool ChatPinned { get; set; }

    /// <summary>Whether Enter sends in AI Chat (else Ctrl+Enter does).</summary>
    [JsonPropertyName("chat_send_on_enter")]
    public bool ChatSendOnEnter { get; set; } = true;

    /// <summary>Whether connected MCP tools are offered in AI Chat without <c>@mcp</c>.</summary>
    [JsonPropertyName("auto_mcp_tools")]
    public bool AutoMcpTools { get; set; } = true;

    /// <summary>Whether read-only MCP tools run without asking during a chat.</summary>
    [JsonPropertyName("mcp_allow_readonly_session")]
    public bool McpAllowReadonlySession { get; set; }

    /// <summary>Every value as one line, for change detection.</summary>
    public string Fingerprint() => string.Join('\u001e', QuickProvider, QuickModel, QuickPrefixEnabled, QuickInlineMode,
        CustomOpenAiName, CustomOpenAiUrl, ChatPinned, ChatSendOnEnter, AutoMcpTools, McpAllowReadonlySession);
}

/// <summary>One provider probe: whether it answered, how fast, and what went wrong.</summary>
public sealed record ProviderTestResult
{
    /// <summary>Whether it answered.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>The round trip in milliseconds.</summary>
    [JsonPropertyName("latency_ms")]
    public ulong LatencyMs { get; set; }

    /// <summary>How many models it listed.</summary>
    [JsonPropertyName("model_count")]
    public int ModelCount { get; set; }

    /// <summary>"ok", "auth", "quota", "network" or "config".</summary>
    [JsonPropertyName("error_kind")]
    public string ErrorKind { get; set; } = "";

    /// <summary>A sanitized line (never a key or a raw body).</summary>
    [JsonPropertyName("message")]
    public string Message { get; set; } = "";
}

/// <summary>The answer of <c>test_provider</c>.</summary>
public sealed record AiProviderTestReply
{
    /// <summary>The provider probed.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>What the probe found.</summary>
    [JsonPropertyName("result")]
    public ProviderTestResult Result { get; set; } = new();

    /// <summary>Every provider's status after it.</summary>
    [JsonPropertyName("providers")]
    public IReadOnlyList<AiProvider> Providers { get; set; } = [];
}

/// <summary>How many models one provider listed in <c>fetch_models</c>.</summary>
public sealed record AiFetchCount
{
    /// <summary>The provider.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>The models it listed.</summary>
    [JsonPropertyName("count")]
    public int Count { get; set; }
}

/// <summary>Why one provider listed no models in <c>fetch_models</c>.</summary>
public sealed record AiFetchError
{
    /// <summary>The provider.</summary>
    [JsonPropertyName("provider")]
    public string Provider { get; set; } = "";

    /// <summary>The sanitized line.</summary>
    [JsonPropertyName("error")]
    public string Error { get; set; } = "";
}

/// <summary>The answer of <c>fetch_models</c>.</summary>
public sealed record AiFetchModelsReply
{
    /// <summary>The providers that listed models.</summary>
    [JsonPropertyName("fetched")]
    public IReadOnlyList<AiFetchCount> Fetched { get; set; } = [];

    /// <summary>The providers that failed.</summary>
    [JsonPropertyName("errors")]
    public IReadOnlyList<AiFetchError> Errors { get; set; } = [];

    /// <summary>Every provider's status after it.</summary>
    [JsonPropertyName("providers")]
    public IReadOnlyList<AiProvider> Providers { get; set; } = [];

    /// <summary>Every model now known.</summary>
    [JsonPropertyName("models")]
    public IReadOnlyList<AiModel> Models { get; set; } = [];

    /// <summary>How many models were listed in all.</summary>
    [JsonIgnore]
    public int Total => Fetched.Sum(f => f.Count);
}

/// <summary>Something the user attached to a prompt: a file's text, an image as base64, a note or a selection.</summary>
public sealed record AiAttachment
{
    /// <summary>"file", "note", "image", "selection" or "clipboard".</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "file";

    /// <summary>What the strip shows (a file name, "Pasted image").</summary>
    [JsonPropertyName("label")]
    public string Label { get; set; } = "";

    /// <summary>The text, or the image's base64.</summary>
    [JsonPropertyName("content")]
    public string Content { get; set; } = "";

    /// <summary>Its media type.</summary>
    [JsonPropertyName("mime")]
    public string Mime { get; set; } = "";

    /// <summary>Its size in bytes.</summary>
    [JsonPropertyName("size_bytes")]
    public long SizeBytes { get; set; }

    /// <summary>Whether a long text was cut to the core's limit.</summary>
    [JsonPropertyName("truncated")]
    public bool Truncated { get; set; }

    /// <summary>Whether it is an image.</summary>
    [JsonIgnore]
    public bool IsImage => Kind == "image";
}

/// <summary>What a kept message remembers of an attachment: no content, only its label and size.</summary>
public sealed record AiAttachmentMeta
{
    /// <summary>"file", "note", "image", "selection" or "clipboard".</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>The label.</summary>
    [JsonPropertyName("label")]
    public string Label { get; set; } = "";

    /// <summary>Its media type.</summary>
    [JsonPropertyName("mime")]
    public string Mime { get; set; } = "";

    /// <summary>Its size in bytes.</summary>
    [JsonPropertyName("size_bytes")]
    public long SizeBytes { get; set; }
}

/// <summary>A chat as Markdown (<c>chat_export</c>).</summary>
public sealed record AiChatExport
{
    /// <summary>The chat.</summary>
    [JsonPropertyName("chat_id")]
    public string ChatId { get; set; } = "";

    /// <summary>Its title.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>The document.</summary>
    [JsonPropertyName("markdown")]
    public string Markdown { get; set; } = "";
}

/// <summary>The source-generated serializer for the AI payloads (no reflection under NativeAOT).</summary>
[JsonSerializable(typeof(AiState))]
[JsonSerializable(typeof(AiStream))]
[JsonSerializable(typeof(AiChatDetail))]
[JsonSerializable(typeof(AiCommand))]
[JsonSerializable(typeof(AiDiscovery))]
[JsonSerializable(typeof(AiResolvedContext))]
[JsonSerializable(typeof(AiRoutingSettings))]
[JsonSerializable(typeof(ProviderTestResult))]
[JsonSerializable(typeof(AiProviderTestReply))]
[JsonSerializable(typeof(AiFetchModelsReply))]
[JsonSerializable(typeof(AiAttachment))]
[JsonSerializable(typeof(AiAttachmentMeta))]
[JsonSerializable(typeof(AiChatExport))]
[JsonSerializable(typeof(AiMessage))]
[JsonSerializable(typeof(AiEnvelope))]
internal sealed partial class AiJsonContext : JsonSerializerContext;

/// <summary>Every wrapped answer of the AI commands in one shape: each command fills one of these lists or values.</summary>
internal sealed record AiEnvelope
{
    [JsonPropertyName("chats")]
    public IReadOnlyList<AiChat>? Chats { get; set; }

    [JsonPropertyName("chat")]
    public AiChat? Chat { get; set; }

    [JsonPropertyName("commands")]
    public IReadOnlyList<AiCommand>? Commands { get; set; }

    [JsonPropertyName("command")]
    public AiCommand? Command { get; set; }

    [JsonPropertyName("memories")]
    public IReadOnlyList<AiMemory>? Memories { get; set; }

    [JsonPropertyName("memory")]
    public AiMemory? Memory { get; set; }

    [JsonPropertyName("history")]
    public IReadOnlyList<AiQuickHistoryItem>? History { get; set; }

    [JsonPropertyName("providers")]
    public IReadOnlyList<AiProvider>? Providers { get; set; }

    [JsonPropertyName("models")]
    public IReadOnlyList<AiModel>? Models { get; set; }

    [JsonPropertyName("imported")]
    public int Imported { get; set; }

    [JsonPropertyName("has_key")]
    public bool HasKey { get; set; }

    [JsonPropertyName("text")]
    public string? Text { get; set; }

    [JsonPropertyName("ok")]
    public bool Ok { get; set; }
}
