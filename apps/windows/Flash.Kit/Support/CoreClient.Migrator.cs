using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>Executes one JSON-encoded 30-Second Full Migrator command (<c>formats</c>, <c>preview</c>, or <c>apply</c>) and returns the core's JSON response.</summary>
    string MigratorCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Migrator service is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public string MigratorCommandJson(string commandJson) => LiveCore.MigratorCommandJson(commandJson);
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public string MigratorCommandJson(string commandJson) => throw Missing();
}
