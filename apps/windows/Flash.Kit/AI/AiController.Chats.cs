namespace Flash.Kit.AI;

/// <summary>Chats and their turns, the AI Commands, memories and the Quick AI history.</summary>
public sealed partial class AiController
{
    /// <summary>The chats, pinned first then newest, optionally with the archived ones and matching a search.</summary>
    public IReadOnlyList<AiChat> Chats(bool includeArchived = false, string query = "") =>
        Send(AiJson.ChatList(includeArchived, query)) is { } json ? AiJson.Chats(json) : [];

    /// <summary>A chat with its messages, or null.</summary>
    public AiChatDetail? Chat(string id) => Send(AiJson.WithId("chat_get", id)) is { } json ? AiJson.ChatDetail(json) : null;

    /// <summary>Starts an empty chat.</summary>
    public AiChat? CreateChat(string title = "", string provider = "", string model = "") =>
        Send(AiJson.ChatCreate(title, provider, model)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Sends a turn; an empty <paramref name="chatId"/> starts a new chat. Null when refused.</summary>
    public AiStream? SendChat(string chatId, AiAsk ask)
    {
        ArgumentNullException.ThrowIfNull(ask);
        if (!Current.Enabled)
        {
            _status("Flash AI is off. Turn it on in Settings › AI.");
            return null;
        }
        if (ask.Prompt.Trim().Length == 0)
        {
            return null;
        }
        return Started(Send(AiJson.ChatSend(chatId, WithPendingImage(ask))));
    }

    /// <summary>Drops a chat's last answer and asks again, with another model when one is given.</summary>
    public AiStream? RegenerateChat(string chatId, string provider = "", string model = "") =>
        chatId.Length == 0 ? null : Started(Send(AiJson.ChatRegenerate(chatId, provider, model)));

    /// <summary>Rewrites one of the user's turns, drops what followed and asks again.</summary>
    public AiStream? EditChatMessage(string chatId, string messageId, string content, string provider = "", string model = "")
    {
        if (chatId.Length == 0 || messageId.Length == 0 || content.Trim().Length == 0)
        {
            return null;
        }
        return Started(Send(AiJson.ChatEditMessage(chatId, messageId, content, provider, model)));
    }

    /// <summary>Deletes one turn of a chat.</summary>
    public bool DeleteChatMessage(string chatId, string messageId) =>
        Send(AiJson.ChatDeleteMessage(chatId, messageId)) is not null;

    /// <summary>A chat as a Markdown document, or null.</summary>
    public AiChatExport? ExportChat(string chatId) =>
        Send(AiJson.ChatExportOp(chatId)) is { } json ? AiJson.ChatExport(json) : null;

    /// <summary>Lets read-only MCP tools run without asking in one chat, for this session; mutating tools still
    /// ask every time.</summary>
    public bool AllowReadOnlyTools(string chatId, bool allow) =>
        chatId.Length > 0 && Send(AiJson.ChatAllowReadonlyTools(chatId, allow)) is not null;

    /// <summary>Renames a chat.</summary>
    public AiChat? RenameChat(string id, string title) =>
        title.Trim().Length == 0 ? null : Send(AiJson.ChatRename(id, title)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Pins or unpins a chat.</summary>
    public AiChat? PinChat(string id, bool pinned) => Send(AiJson.ChatPin(id, pinned)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Archives or restores a chat.</summary>
    public AiChat? ArchiveChat(string id, bool archived) => Send(AiJson.ChatArchive(id, archived)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Deletes a chat and its messages.</summary>
    public bool DeleteChat(string id) => Send(AiJson.WithId("chat_delete", id)) is not null;

    /// <summary>The built-in commands, then the user's own.</summary>
    public IReadOnlyList<AiCommand> Commands() => Send(AiJson.Op("command_list")) is { } json ? AiJson.Commands(json) : [];

    /// <summary>Saves a command (new when its id is empty); null when refused.</summary>
    public AiCommand? SaveCommand(AiCommand command)
    {
        ArgumentNullException.ThrowIfNull(command);
        if (command.Title.Trim().Length == 0 || command.Prompt.Trim().Length == 0)
        {
            _status("A command needs a title and a prompt");
            return null;
        }
        return Send(AiJson.CommandSave(command)) is { } json ? AiJson.SavedCommand(json) : null;
    }

    /// <summary>Deletes one of the user's commands; a built-in one is refused.</summary>
    public bool DeleteCommand(string id) => Send(AiJson.WithId("command_delete", id)) is not null;

    /// <summary>The user's commands as a JSON document, or null.</summary>
    public string? ExportCommands() => Send(AiJson.Op("command_export"));

    /// <summary>Imports an exported document; the number taken, or null when it was refused.</summary>
    public int? ImportCommands(string json) => Send(AiJson.CommandImport(json)) is { } answer ? AiJson.Imported(answer) : null;

    /// <summary>The saved memories, newest first.</summary>
    public IReadOnlyList<AiMemory> Memories() => Send(AiJson.Op("memory_list")) is { } json ? AiJson.Memories(json) : [];

    /// <summary>Saves a memory.</summary>
    public AiMemory? AddMemory(string content) =>
        content.Trim().Length == 0 ? null : Send(AiJson.MemoryAdd(content)) is { } json ? AiJson.Memory(json) : null;

    /// <summary>Deletes a memory.</summary>
    public bool DeleteMemory(string id) => Send(AiJson.WithId("memory_delete", id)) is not null;

    /// <summary>Deletes every memory.</summary>
    public bool ClearMemories() => Send(AiJson.Op("memory_clear")) is not null;

    /// <summary>The Quick AI history, newest first.</summary>
    public IReadOnlyList<AiQuickHistoryItem> QuickHistory() => Send(AiJson.Op("quick_history_list")) is { } json ? AiJson.History(json) : [];

    /// <summary>Deletes the Quick AI history.</summary>
    public bool ClearQuickHistory() => Send(AiJson.Op("quick_history_clear")) is not null;
}
