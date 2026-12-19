using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>The Flash Sparks (Agents) state as redacted JSON (projects, inbox, presence, environments).</summary>
    string AgentsStateJson() => throw new FlashException(FlashErrorKind.Internal, "Flash Sparks is not available", "");

    /// <summary>Runs one JSON Flash Sparks command and returns the core's JSON answer.</summary>
    string AgentsCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Flash Sparks is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public string AgentsStateJson() => LiveCore.AgentsStateJson();

    /// <inheritdoc />
    public string AgentsCommandJson(string commandJson) => LiveCore.AgentsCommandJson(commandJson);
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public string AgentsStateJson() => throw Missing();

    /// <inheritdoc />
    public string AgentsCommandJson(string commandJson) => throw Missing();
}
