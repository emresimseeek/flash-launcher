using Flash.Core;

namespace Flash.Kit.Support;

public partial interface ICoreClient
{
    /// <summary>The Flash account's in-memory snapshot: no network and no secret-store read.</summary>
    AccountRecord Account() => throw new FlashException(FlashErrorKind.NotFound, "account service is not available", "");

    /// <summary>Starts a device-code sign-in; progress arrives as account events.</summary>
    void SignIn() => throw new FlashException(FlashErrorKind.NotFound, "account service is not available", "");

    /// <summary>Cancels a sign-in in progress or signs out.</summary>
    void SignOut() => throw new FlashException(FlashErrorKind.NotFound, "account service is not available", "");

    /// <summary>Asks the core to read the account again (rate-limited inside the core).</summary>
    void RefreshAccount() => throw new FlashException(FlashErrorKind.NotFound, "account service is not available", "");
}

public sealed partial class CoreClient
{
    /// <inheritdoc />
    public AccountRecord Account() => LiveCore.Account();

    /// <inheritdoc />
    public void SignIn() => LiveCore.SignIn();

    /// <inheritdoc />
    public void SignOut() => LiveCore.SignOut();

    /// <inheritdoc />
    public void RefreshAccount() => LiveCore.RefreshAccount();
}

public sealed partial class NoCoreClient
{
    /// <inheritdoc />
    public AccountRecord Account() => throw Missing();

    /// <inheritdoc />
    public void SignIn() => throw Missing();

    /// <inheritdoc />
    public void SignOut() => throw Missing();

    /// <inheritdoc />
    public void RefreshAccount() => throw Missing();
}
