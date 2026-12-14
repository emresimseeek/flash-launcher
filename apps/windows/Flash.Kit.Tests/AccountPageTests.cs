using Flash.Core;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// The Flash Account page and the sidebar's account card, as the Mac's account tab: every state's lines and
/// actions, the local-only wording without a server, and an idle signed-out account that reads only the in-memory
/// snapshot (no refresh, so no network and no secret-store read).
/// </summary>
public sealed class AccountPageTests
{
    private static AccountRecord Record(
        AccountState state,
        AccountFlags flags = AccountFlags.Server,
        AccountReason reason = AccountReason.None,
        string email = "",
        string userCode = "",
        string verificationUri = "",
        string verificationUriComplete = "",
        string manageUrl = "",
        string serverOrigin = "",
        long codeExpiresAt = 0,
        uint backupCodes = 0) =>
        new(state, reason, flags, backupCodes, codeExpiresAt, 0, 0, 0, 0, 0, 0, 0, email, userCode,
            verificationUri, verificationUriComplete, manageUrl, serverOrigin);

    private static (AccountPageModel Model, SettingsCore Core, List<Uri> Opened, List<string> Copied) Model(AccountRecord? record)
    {
        var core = new SettingsCore { AccountNow = record };
        var opened = new List<Uri>();
        var copied = new List<string>();
        return (new AccountPageModel(core, opened.Add, copied.Add), core, opened, copied);
    }

    [Fact]
    public void ASignedOutAccountWithAServerOffersSignInAndReadsOnlyTheSnapshot()
    {
        var (model, core, opened, _) = Model(Record(AccountState.SignedOut));
        model.Appeared();
        Assert.Equal(AccountState.SignedOut, model.State);
        Assert.True(model.IsServerConfigured);
        Assert.Equal("Flash Account", model.Headline);
        Assert.Contains("Sign in to sync", model.Detail);
        Assert.Null(model.ProblemText);
        Assert.Equal(new AccountSummary("Flash Account", "Sign in & Sync", null), model.Summary);
        // Idle and signed out: one snapshot read, never a refresh, so nothing reaches the network or the credentials.
        Assert.Equal(["read"], core.AccountCalls);
        Assert.Empty(opened);
    }

    [Fact]
    public void WithoutAServerTheAccountIsLocalOnly()
    {
        var (model, core, _, _) = Model(Record(AccountState.SignedOut, AccountFlags.None));
        model.Appeared();
        Assert.False(model.IsServerConfigured);
        Assert.Equal("Everything stays on this PC. Sign in only if you want to sync across devices.", model.Detail);
        Assert.Equal("Local only", model.Summary.Caption);
        Assert.Equal(["read"], core.AccountCalls);
    }

    [Fact]
    public void AnAppWithoutAnAccountServiceReadsAsLocalOnly()
    {
        var (model, core, _, _) = Model(null);
        model.Appeared();
        Assert.Null(model.Record);
        Assert.Equal(AccountState.SignedOut, model.State);
        Assert.False(model.IsServerConfigured);
        Assert.Equal(new AccountSummary("Flash Account", "Local only", null), model.Summary);
        Assert.Equal(["read"], core.AccountCalls);
    }

    [Fact]
    public void StartingWaitsForTheCodeAndCanBeCancelled()
    {
        var (model, core, _, _) = Model(Record(AccountState.Starting));
        model.Appeared();
        Assert.Equal("Getting sign-in code\u2026", model.Headline);
        Assert.Equal("", model.Detail);
        Assert.Equal("Getting sign-in code\u2026", model.Summary.Caption);
        model.SignOut();
        Assert.Equal(["read", "sign-out", "read"], core.AccountCalls);
    }

    [Fact]
    public void AwaitingApprovalShowsTheCodeOpensTheBrowserOnceAndCopiesTheCode()
    {
        var record = Record(AccountState.AwaitingApproval, userCode: "WDJB-MJHT", verificationUri: "https://flash.example/device",
            verificationUriComplete: "https://flash.example/device?code=WDJB-MJHT", codeExpiresAt: 1_800_000_000);
        var (model, core, opened, copied) = Model(record);
        model.Appeared();
        Assert.Equal("Approve in browser: WDJB-MJHT", model.Headline);
        Assert.StartsWith("Check flash.example/device and confirm this code.", model.Detail);
        Assert.NotNull(model.CodeExpiresText);
        Assert.Equal("Approve in browser", model.Summary.Caption);
        Assert.Equal([new Uri("https://flash.example/device?code=WDJB-MJHT")], opened);

        // The same code is never opened twice by itself; the button opens it again on request.
        model.Reload();
        Assert.Single(opened);
        model.OpenBrowser();
        Assert.Equal(2, opened.Count);

        model.CopyCode();
        Assert.Equal(["WDJB-MJHT"], copied);
        Assert.DoesNotContain("refresh", core.AccountCalls);
    }

    [Fact]
    public void OnlyAWebAddressIsEverOpened()
    {
        var (model, _, opened, _) = Model(Record(AccountState.AwaitingApproval, userCode: "AAAA", verificationUri: "file:///C:/Windows/notepad.exe"));
        model.Appeared();
        model.OpenBrowser();
        Assert.Null(model.VerificationUrl);
        Assert.Empty(opened);
    }

    [Fact]
    public void SignedInShowsTheEmailItsInitialAndRefreshesOnAppear()
    {
        var record = Record(AccountState.SignedIn, AccountFlags.Server | AccountFlags.TwoFactor, email: "ada@example.com",
            manageUrl: "https://flash.example/account", backupCodes: 7);
        var (model, core, opened, _) = Model(record);
        model.Appeared();
        Assert.Equal("ada@example.com", model.Headline);
        Assert.Equal("Two-factor sign-in: On (7 backup codes left)", model.Detail);
        Assert.Equal(new AccountSummary("ada@example.com", "Signed in", "A"), model.Summary);
        Assert.Equal(["read", "refresh", "read"], core.AccountCalls);
        Assert.True(model.CanManage);
        model.OpenManage();
        Assert.Equal([new Uri("https://flash.example/account")], opened);
        model.Refresh();
        model.SignOut();
        Assert.Equal(["read", "refresh", "read", "refresh", "read", "sign-out", "read"], core.AccountCalls);
    }

    [Fact]
    public void AStaleSignedInAccountSaysItIsNotCheckedYet()
    {
        var summary = AccountSummary.Of(Record(AccountState.SignedIn, AccountFlags.Server | AccountFlags.Stale, email: "zoe@example.com"));
        Assert.Equal("Signed in, not checked yet", summary.Caption);
        Assert.Equal("Z", summary.Initial);
    }

    [Fact]
    public void SigningOutCanBeCancelledAndNeverRefreshes()
    {
        var (model, core, _, _) = Model(Record(AccountState.SigningOut));
        model.Appeared();
        model.Refresh();
        Assert.Equal("Signing out\u2026", model.Headline);
        Assert.Equal("Signing out\u2026", model.Summary.Caption);
        Assert.Equal(["read"], core.AccountCalls);
    }

    [Fact]
    public void SignInAsksTheCoreAndReadsTheSnapshotAgain()
    {
        var (model, core, _, _) = Model(Record(AccountState.SignedOut));
        model.SignIn();
        Assert.Equal(["sign-in", "read"], core.AccountCalls);
    }

    [Fact]
    public void TheReasonLineFollowsTheCoresReason()
    {
        var (model, _, _, _) = Model(Record(AccountState.SignedOut, reason: AccountReason.CodeExpired));
        model.Appeared();
        Assert.Equal("The sign-in code expired. Try again.", model.ProblemText);
        Assert.Equal("Flash couldn't use Windows Credential Manager (error 5).", AccountPageModel.ReasonText(AccountReason.SecretStore, 5));
        Assert.Null(AccountPageModel.ReasonText(AccountReason.None, 0));
        foreach (var reason in Enum.GetValues<AccountReason>().Where(r => r != AccountReason.None))
        {
            Assert.False(string.IsNullOrWhiteSpace(AccountPageModel.ReasonText(reason, 0)));
        }
    }

    [Fact]
    public void ADevelopmentServerIsNamedWhileSignedOut()
    {
        var (model, _, _, _) = Model(Record(AccountState.SignedOut, AccountFlags.Server | AccountFlags.DevelopmentServer, serverOrigin: "http://localhost:8787"));
        model.Appeared();
        Assert.Equal("Development server: http://localhost:8787", model.DevelopmentServerText);
    }

    [Fact]
    public void TheServersNoticesShowForASignedInAccountOnly()
    {
        var flags = AccountFlags.Server | AccountFlags.RecoveryDue | AccountFlags.DeletionPending;
        var signedIn = Record(AccountState.SignedIn, flags, email: "ada@example.com") with { DeletionPurgeAt = 1_800_000_000 };
        var (model, _, _, _) = Model(signedIn);
        model.Reload();
        Assert.Equal(2, model.Banners.Count);
        Assert.StartsWith("Two-factor recovery can now be finished.", model.Banners[0]);
        Assert.StartsWith("This account will be deleted on", model.Banners[1]);

        var (signedOut, _, _, _) = Model(signedIn with { State = AccountState.SignedOut });
        signedOut.Reload();
        Assert.Empty(signedOut.Banners);
    }

    [Fact]
    public void TheAccountPageHasNoSidebarLineAndTheCardReadsTheSnapshot()
    {
        var core = new SettingsCore { AccountNow = Record(AccountState.SignedOut, AccountFlags.None) };
        var registry = new SettingsPageRegistry();
        registry.Register(new("general", "General", "Setting", c => new AccountPageModel(c), [], (_, _) => new object()));
        registry.Register(new("account", "Flash Account", "Contact", c => new AccountPageModel(c), AccountPageModel.Sections, (_, _) => new object())
        {
            Group = SettingsGroups.System,
            HoldsAccount = true,
            InSidebar = false,
        });
        var lines = SettingsSidebarLayout.Build(registry.Entries);
        Assert.DoesNotContain(lines, l => l.Entry?.Id == "account");
        Assert.DoesNotContain(lines, l => l.IsHeader && l.Group == SettingsGroups.System);
        Assert.Equal("account", registry.Resolve("account").Id);
        Assert.Equal("general", registry.Resolve("gone").Id);

        var settings = new SettingsModel(registry, core, new MemoryStore());
        Assert.Equal(new AccountSummary("Flash Account", "Local only", null), settings.AccountSummary());
        Assert.Equal(["read"], core.AccountCalls);
    }

    [Fact]
    public void AnAccountEventReloadsTheAccountPage()
    {
        var core = new SettingsCore { AccountNow = Record(AccountState.SignedOut) };
        var registry = new SettingsPageRegistry();
        registry.Register(new("account", "Flash Account", "Contact", c => new AccountPageModel(c), AccountPageModel.Sections, (_, _) => new object()));
        var settings = new SettingsModel(registry, core, new MemoryStore());
        var model = (AccountPageModel)settings.Select("account");
        model.Reload();
        core.AccountNow = Record(AccountState.AwaitingApproval, userCode: "ABCD");
        settings.OnSettingsChanged(AccountPageModel.Section);
        Assert.Equal(AccountState.AwaitingApproval, model.State);
        Assert.DoesNotContain("refresh", core.AccountCalls);
    }
}
