using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>The redacted Flash Browser Extension bridge state as the core's JSON (never holds tokens, URLs, or page content).</summary>
    string BrowserStateJson() => throw new FlashException(FlashErrorKind.Internal, "Browser Extension bridge is not available", "");

    /// <summary>Runs one JSON Flash Browser Extension command and returns the core's JSON answer.</summary>
    string BrowserCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Browser Extension bridge is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public string BrowserStateJson() => core.BrowserStateJson();

    /// <inheritdoc />
    public string BrowserCommandJson(string commandJson) => core.BrowserCommandJson(commandJson);
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public string BrowserStateJson() => throw Missing();

    /// <inheritdoc />
    public string BrowserCommandJson(string commandJson) => throw Missing();
}
