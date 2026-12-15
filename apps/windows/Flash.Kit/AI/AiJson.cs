using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.AI;

/// <summary>Reads the core's AI answers and writes its commands, with no reflection (NativeAOT).</summary>
public static class AiJson
{
    /// <summary>The state payload.</summary>
    public static AiState State(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiState) ?? AiState.Empty;

    /// <summary>A stream snapshot (<c>ask</c>, <c>chat_send</c>, <c>cancel</c>, <c>stream_snapshot</c>).</summary>
    public static AiStream Stream(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiStream) ?? AiStream.Idle;

    /// <summary>A chat with its messages.</summary>
    public static AiChatDetail ChatDetail(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiChatDetail) ?? new AiChatDetail();

    /// <summary>A local model search's answer.</summary>
    public static AiDiscovery Discovery(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiDiscovery) ?? new AiDiscovery();

    /// <summary>A resolved context.</summary>
    public static AiResolvedContext Context(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiResolvedContext) ?? new AiResolvedContext();

    /// <summary>The chats of <c>chat_list</c>.</summary>
    public static IReadOnlyList<AiChat> Chats(string json) => Envelope(json).Chats ?? [];

    /// <summary>The chat of <c>chat_create</c>, <c>chat_rename</c>, <c>chat_pin</c>, <c>chat_archive</c> and the promotion.</summary>
    public static AiChat? Chat(string json) => Envelope(json).Chat;

    /// <summary>The commands of <c>command_list</c>.</summary>
    public static IReadOnlyList<AiCommand> Commands(string json) => Envelope(json).Commands ?? [];

    /// <summary>The command of <c>command_save</c>.</summary>
    public static AiCommand? SavedCommand(string json) => Envelope(json).Command;

    /// <summary>The memories of <c>memory_list</c>.</summary>
    public static IReadOnlyList<AiMemory> Memories(string json) => Envelope(json).Memories ?? [];

    /// <summary>The memory of <c>memory_add</c>.</summary>
    public static AiMemory? Memory(string json) => Envelope(json).Memory;

    /// <summary>The history of <c>quick_history_list</c>.</summary>
    public static IReadOnlyList<AiQuickHistoryItem> History(string json) => Envelope(json).History ?? [];

    /// <summary>The models of <c>list_models</c>.</summary>
    public static IReadOnlyList<AiModel> Models(string json) => Envelope(json).Models ?? [];

    /// <summary>How many commands <c>command_import</c> took.</summary>
    public static int Imported(string json) => Envelope(json).Imported;

    /// <summary>Whether a key answer says a key is saved.</summary>
    public static bool HasKey(string json) => Envelope(json).HasKey;

    /// <summary>The answer of <c>test_provider</c>.</summary>
    public static AiProviderTestReply ProviderTest(string json) =>
        JsonSerializer.Deserialize(json, AiJsonContext.Default.AiProviderTestReply) ?? new AiProviderTestReply();

    /// <summary>The answer of <c>fetch_models</c>.</summary>
    public static AiFetchModelsReply FetchModels(string json) =>
        JsonSerializer.Deserialize(json, AiJsonContext.Default.AiFetchModelsReply) ?? new AiFetchModelsReply();

    /// <summary>The answer of <c>chat_export</c>.</summary>
    public static AiChatExport ChatExport(string json) =>
        JsonSerializer.Deserialize(json, AiJsonContext.Default.AiChatExport) ?? new AiChatExport();

    /// <summary>The answer of <c>read_attachment_file</c>.</summary>
    public static AiAttachment Attachment(string json) =>
        JsonSerializer.Deserialize(json, AiJsonContext.Default.AiAttachment) ?? new AiAttachment();

    /// <summary>The text of <c>clean_replacement</c>, or null.</summary>
    public static string? CleanedText(string json) => Envelope(json).Text;

    /// <summary>Whether an answer says <c>"ok": true</c>.</summary>
    public static bool IsOk(string json) => Envelope(json).Ok;

    /// <summary><c>stream_snapshot</c> of one stream, or of the latest when <paramref name="streamId"/> is 0.</summary>
    public static string StreamSnapshot(ulong streamId) => Command("stream_snapshot", w => WriteStreamId(w, streamId));

    /// <summary><c>cancel</c> of one stream, or of the latest when <paramref name="streamId"/> is 0.</summary>
    public static string Cancel(ulong streamId) => Command("cancel", w => WriteStreamId(w, streamId));

    /// <summary><c>test_provider</c>, with an address to try instead of the saved one.</summary>
    public static string TestProvider(string provider, string baseUrl = "") => Command("test_provider", w =>
    {
        w.WriteString("provider", provider);
        WriteIfAny(w, "base_url", baseUrl.Trim());
    });

    /// <summary><c>fetch_models</c> for one provider, or every configured one when empty.</summary>
    public static string FetchModelsOp(string provider, string baseUrl = "") => Command("fetch_models", w =>
    {
        WriteIfAny(w, "provider", provider);
        WriteIfAny(w, "base_url", baseUrl.Trim());
    });

    /// <summary><c>chat_regenerate</c>: drops the last answer and asks again, optionally with another model.</summary>
    public static string ChatRegenerate(string chatId, string provider = "", string model = "") => Command("chat_regenerate", w =>
    {
        w.WriteString("chat_id", chatId);
        WriteIfAny(w, "provider", provider);
        WriteIfAny(w, "model", model);
    });

    /// <summary><c>chat_edit_message</c>: rewrites a user turn, drops what followed and asks again.</summary>
    public static string ChatEditMessage(string chatId, string messageId, string content, string provider = "", string model = "") =>
        Command("chat_edit_message", w =>
        {
            w.WriteString("chat_id", chatId);
            w.WriteString("message_id", messageId);
            w.WriteString("content", content.Trim());
            WriteIfAny(w, "provider", provider);
            WriteIfAny(w, "model", model);
        });

    /// <summary><c>chat_delete_message</c>.</summary>
    public static string ChatDeleteMessage(string chatId, string messageId) => Command("chat_delete_message", w =>
    {
        w.WriteString("chat_id", chatId);
        w.WriteString("message_id", messageId);
    });

    /// <summary><c>chat_export</c>.</summary>
    public static string ChatExportOp(string chatId) => Command("chat_export", w => w.WriteString("chat_id", chatId));

    /// <summary><c>chat_allow_readonly_tools</c>.</summary>
    public static string ChatAllowReadonlyTools(string chatId, bool allow) => Command("chat_allow_readonly_tools", w =>
    {
        w.WriteString("chat_id", chatId);
        w.WriteBoolean("allow", allow);
    });

    /// <summary><c>read_attachment_file</c>. The path is the user's and passes only through this string.</summary>
    public static string ReadAttachmentFile(string path) => Command("read_attachment_file", w => w.WriteString("path", path));

    /// <summary><c>clean_replacement</c>.</summary>
    public static string CleanReplacement(string text) => Command("clean_replacement", w => w.WriteString("text", text));

    /// <summary>A command with only its op.</summary>
    public static string Op(string op) => Command(op, _ => { });

    /// <summary><c>ask</c>: a free prompt, or an AI Command over a selection.</summary>
    public static string Ask(AiAsk ask) => Command("ask", w =>
    {
        WriteIfAny(w, "prompt", ask.Prompt);
        WriteIfAny(w, "command_id", ask.CommandId);
        WriteIfAny(w, "selection", ask.Selection);
        WriteIfAny(w, "argument", ask.Argument);
        WriteRequest(w, ask);
    });

    /// <summary><c>chat_send</c>: a turn in <paramref name="chatId"/>, or a new chat when it is empty.</summary>
    public static string ChatSend(string chatId, AiAsk ask) => Command("chat_send", w =>
    {
        WriteIfAny(w, "chat_id", chatId);
        w.WriteString("prompt", ask.Prompt);
        WriteIfAny(w, "selection", ask.Selection);
        WriteRequest(w, ask);
    });

    /// <summary><c>chat_list</c>.</summary>
    public static string ChatList(bool includeArchived, string query) => Command("chat_list", w =>
    {
        w.WriteBoolean("include_archived", includeArchived);
        WriteIfAny(w, "query", query.Trim());
    });

    /// <summary>A command naming one item by id (<c>chat_get</c>, <c>chat_delete</c>, <c>command_delete</c>, <c>memory_delete</c>).</summary>
    public static string WithId(string op, string id) => Command(op, w => w.WriteString("id", id));

    /// <summary><c>chat_create</c>.</summary>
    public static string ChatCreate(string title, string provider, string model) => Command("chat_create", w =>
    {
        WriteIfAny(w, "title", title.Trim());
        WriteIfAny(w, "provider", provider);
        WriteIfAny(w, "model", model);
    });

    /// <summary><c>chat_rename</c>.</summary>
    public static string ChatRename(string id, string title) => Command("chat_rename", w =>
    {
        w.WriteString("id", id);
        w.WriteString("title", title.Trim());
    });

    /// <summary><c>chat_pin</c>.</summary>
    public static string ChatPin(string id, bool pinned) => Command("chat_pin", w =>
    {
        w.WriteString("id", id);
        w.WriteBoolean("pinned", pinned);
    });

    /// <summary><c>chat_archive</c>.</summary>
    public static string ChatArchive(string id, bool archived) => Command("chat_archive", w =>
    {
        w.WriteString("id", id);
        w.WriteBoolean("archived", archived);
    });

    /// <summary><c>command_save</c>; an empty or built-in id makes a new command.</summary>
    public static string CommandSave(AiCommand command) => Command("command_save", w =>
    {
        WriteIfAny(w, "id", command.Id);
        w.WriteString("title", command.Title.Trim());
        w.WriteString("prompt", command.Prompt.Trim());
        WriteIfAny(w, "icon", command.Icon);
        WriteIfAny(w, "provider", command.Provider.Trim());
        WriteIfAny(w, "model", command.Model.Trim());
        WriteIfAny(w, "temperature", command.Temperature.Trim());
        WriteIfAny(w, "slug", AiValues.Slug(command.Slug));
        w.WriteString("output_mode", AiValues.OutputMode(command.OutputMode));
    });

    /// <summary><c>command_import</c> of an exported document.</summary>
    public static string CommandImport(string json) => Command("command_import", w => w.WriteString("json", json));

    /// <summary><c>memory_add</c>.</summary>
    public static string MemoryAdd(string content) => Command("memory_add", w => w.WriteString("content", content.Trim()));

    /// <summary><c>discover_local_models</c> for one local provider, or all of them when empty.</summary>
    public static string Discover(string provider) => Command("discover_local_models", w => WriteIfAny(w, "provider", provider));

    /// <summary><c>set_api_key</c>. The key passes through only this string, which is never logged.</summary>
    public static string SetApiKey(string provider, string key) => Command("set_api_key", w =>
    {
        w.WriteString("provider", provider);
        w.WriteString("api_key", key.Trim());
    });

    /// <summary><c>delete_api_key</c>.</summary>
    public static string DeleteApiKey(string provider) => Command("delete_api_key", w => w.WriteString("provider", provider));

    /// <summary><c>resolve_context</c>.</summary>
    public static string ResolveContext(string prompt, IReadOnlyList<string> tags) => Command("resolve_context", w =>
    {
        w.WriteString("prompt", prompt);
        WriteTags(w, tags);
    });

    /// <summary><c>tool_approve</c>: approves or denies one pending MCP tool call on an active stream.</summary>
    public static string ToolApprove(ulong streamId, string callId, bool allow) =>
        ToolDecision(streamId, callId, allow ? AiToolDecision.Allow : AiToolDecision.Deny);

    /// <summary><c>tool_approve</c> with any decision, including allowing read-only tools for the chat.</summary>
    public static string ToolDecision(ulong streamId, string callId, AiToolDecision decision) => Command("tool_approve", w =>
    {
        w.WriteNumber("stream_id", streamId);
        w.WriteString("call_id", callId);
        w.WriteString("decision", decision switch
        {
            AiToolDecision.Allow => "allow",
            AiToolDecision.AllowReadOnlySession => "allow_readonly_session",
            _ => "deny",
        });
    });

    /// <summary>A JSON object with "op" first, then what <paramref name="fields"/> writes.</summary>
    internal static string Command(string op, Action<Utf8JsonWriter> fields)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var w = new Utf8JsonWriter(buffer))
        {
            w.WriteStartObject();
            w.WriteString("op", op);
            fields(w);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    private static AiEnvelope Envelope(string json) => JsonSerializer.Deserialize(json, AiJsonContext.Default.AiEnvelope) ?? new AiEnvelope();

    private static void WriteRequest(Utf8JsonWriter w, AiAsk ask)
    {
        WriteIfAny(w, "provider", ask.Provider);
        WriteIfAny(w, "model", ask.Model);
        WriteTags(w, ask.ContextTags);
        if (ask.Image is { Base64.Length: > 0 } image)
        {
            w.WriteString("image_base64", image.Base64);
            w.WriteString("image_mime", image.Mime);
        }
        WriteIfAny(w, "front_app", ask.FrontApp.Trim());
        WriteIfAny(w, "window_title", ask.WindowTitle.Trim());
        if (ask.UseMcp is { } useMcp)
        {
            w.WriteBoolean("use_mcp", useMcp);
        }
        if (ask.McpServers.Count > 0)
        {
            w.WriteStartArray("mcp_servers");
            foreach (var server in ask.McpServers)
            {
                w.WriteStringValue(server);
            }
            w.WriteEndArray();
        }
        if (ask.Attachments.Count == 0)
        {
            return;
        }
        w.WriteStartArray("attachments");
        foreach (var a in ask.Attachments)
        {
            w.WriteStartObject();
            w.WriteString("kind", a.Kind);
            w.WriteString("label", a.Label);
            w.WriteString("content", a.Content);
            WriteIfAny(w, "mime", a.Mime);
            w.WriteEndObject();
        }
        w.WriteEndArray();
    }

    private static void WriteStreamId(Utf8JsonWriter w, ulong streamId)
    {
        if (streamId != 0)
        {
            w.WriteNumber("stream_id", streamId);
        }
    }

    private static void WriteTags(Utf8JsonWriter w, IReadOnlyList<string> tags)
    {
        if (tags.Count == 0)
        {
            return;
        }
        w.WriteStartArray("context_tags");
        foreach (var tag in tags)
        {
            w.WriteStringValue(tag);
        }
        w.WriteEndArray();
    }

    private static void WriteIfAny(Utf8JsonWriter w, string name, string value)
    {
        if (value.Length > 0)
        {
            w.WriteString(name, value);
        }
    }
}
