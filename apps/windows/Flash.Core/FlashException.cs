using Flash.Core.Native;

namespace Flash.Core;

/// <summary>The error kinds of the bridge, with the same numbers as <c>FlashStatus</c>.</summary>
public enum FlashErrorKind : uint
{
    /// <summary>A caller passed a value the core cannot accept.</summary>
    InvalidArgument = 1,
    /// <summary>The requested item does not exist.</summary>
    NotFound = 2,
    /// <summary>The OS refused access.</summary>
    PermissionDenied = 3,
    /// <summary>The database stayed locked after retries.</summary>
    DatabaseBusy = 4,
    /// <summary>The database file is damaged.</summary>
    DatabaseCorrupt = 5,
    /// <summary>A file or folder operation failed.</summary>
    Io = 6,
    /// <summary>config.toml could not be parsed or holds a bad value.</summary>
    ConfigInvalid = 7,
    /// <summary>A newer query replaced this one, or the core is shutting down.</summary>
    Cancelled = 8,
    /// <summary>A plugin ran past its time budget.</summary>
    Timeout = 9,
    /// <summary>A bug in the core, including a caught panic.</summary>
    Internal = 10,
    /// <summary>flash.db was written by a newer version of flash; it was left untouched.</summary>
    DatabaseTooNew = 11,
}

/// <summary>An error from the core. The native error object is copied and freed at once.</summary>
public sealed class FlashException(FlashErrorKind kind, string message, string details) : Exception(message)
{
    /// <summary>What kind of failure this is.</summary>
    public FlashErrorKind Kind { get; } = kind;

    /// <summary>Extra context for logs and bug reports; may be empty.</summary>
    public string Details { get; } = details;

    /// <summary>Copies a borrowed native error (an <c>ERROR</c> event payload) without freeing it.</summary>
    internal static unsafe FlashException Copy(FlashError* error) =>
        new((FlashErrorKind)error->kind, Strings.Read(error->message), Strings.Read(error->details));

    /// <summary>Throws for any status other than Ok, taking ownership of <paramref name="error"/>.</summary>
    internal static unsafe void Check(FlashStatus status, FlashError* error)
    {
        if (status == FlashStatus.Ok)
        {
            return;
        }
        if (error == null)
        {
            throw new FlashException((FlashErrorKind)status, $"error {(uint)status}", "");
        }
        try
        {
            throw new FlashException((FlashErrorKind)error->kind, Strings.Read(error->message), Strings.Read(error->details));
        }
        finally
        {
            NativeMethods.flash_error_free(error);
        }
    }
}
