using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>The Flash MCP Hub state as the core's JSON (gateway, servers, clients, counts); never holds secrets.</summary>
    string McpStateJson() => throw new FlashException(FlashErrorKind.Internal, "MCP Hub is not available", "");

    /// <summary>Runs one JSON Flash MCP Hub command and returns the core's JSON answer.</summary>
    string McpCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "MCP Hub is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public string McpStateJson() => LiveCore.McpStateJson();

    /// <inheritdoc />
    public string McpCommandJson(string commandJson) => LiveCore.McpCommandJson(commandJson);
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public string McpStateJson() => throw Missing();

    /// <inheritdoc />
    public string McpCommandJson(string commandJson) => throw Missing();
}
