using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>The redacted Milestone M7 Studio state snapshot as UTF-8 JSON (never contains passphrases or recovery keys).</summary>
    string StudioStateJson() => throw new FlashException(FlashErrorKind.Internal, "Studio service is not available", "");

    /// <summary>Executes one JSON-encoded Milestone M7 Studio command and returns the core's JSON response.</summary>
    string StudioCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Studio service is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public string StudioStateJson() => LiveCore.StudioStateJson();

    /// <inheritdoc />
    public string StudioCommandJson(string commandJson) => LiveCore.StudioCommandJson(commandJson);
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public string StudioStateJson() => throw Missing();

    /// <inheritdoc />
    public string StudioCommandJson(string commandJson) => throw Missing();
}
