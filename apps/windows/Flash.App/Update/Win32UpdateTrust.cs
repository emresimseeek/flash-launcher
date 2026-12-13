using System.Globalization;
using Flash.Kit.Update;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Security.WinTrust;

namespace Flash.App.Update;

/// <summary>
/// The signature check of a downloaded package through WinVerifyTrust with the Authenticode policy
/// (WINTRUST_ACTION_GENERIC_VERIFY_V2), no UI and revocation checked over the whole chain except the root.
/// An MSIX carries its signature in AppxSignature.p7x and the system's AppX subject interface package
/// verifies it, as <c>signtool verify /pa</c> does. Which publisher signed it is pinned separately: the
/// package's Identity Publisher must equal the running package's, and Windows refuses a package whose
/// Publisher differs from its signer.
/// </summary>
internal sealed unsafe class Win32UpdateTrust : IUpdateTrust
{
    /// <inheritdoc />
    public string? Check(string packagePath)
    {
        fixed (char* path = packagePath)
        {
            var file = new WINTRUST_FILE_INFO
            {
                cbStruct = (uint)sizeof(WINTRUST_FILE_INFO),
                pcwszFilePath = path,
            };
            var data = new WINTRUST_DATA
            {
                cbStruct = (uint)sizeof(WINTRUST_DATA),
                dwUIChoice = WINTRUST_DATA_UICHOICE.WTD_UI_NONE,
                fdwRevocationChecks = WINTRUST_DATA_REVOCATION_CHECKS.WTD_REVOKE_WHOLECHAIN,
                dwUnionChoice = WINTRUST_DATA_UNION_CHOICE.WTD_CHOICE_FILE,
                dwStateAction = WINTRUST_DATA_STATE_ACTION.WTD_STATEACTION_VERIFY,
                dwProvFlags = WINTRUST_DATA_PROVIDER_FLAGS.WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
            };
            data.Anonymous.pFile = &file;
            var action = PInvoke.WINTRUST_ACTION_GENERIC_VERIFY_V2;
            var status = PInvoke.WinVerifyTrust(HWND.Null, &action, &data);
            // The state data the verify step allocated is released by a second call with the close action.
            data.dwStateAction = WINTRUST_DATA_STATE_ACTION.WTD_STATEACTION_CLOSE;
            _ = PInvoke.WinVerifyTrust(HWND.Null, &action, &data);
            return status == 0 ? null : "0x" + ((uint)status).ToString("x8", CultureInfo.InvariantCulture);
        }
    }
}
