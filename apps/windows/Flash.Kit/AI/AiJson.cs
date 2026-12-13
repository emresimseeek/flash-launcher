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
    public static string ToolApprove(ulong streamId, string callId, bool allow) => Command("tool_approve", w =>
    {
        w.WriteNumber("stream_id", streamId);
        w.WriteString("call_id", callId);
        w.WriteString("decision", allow ? "allow" : "deny");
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
