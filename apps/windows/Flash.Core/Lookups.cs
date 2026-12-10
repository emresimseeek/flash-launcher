using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Which OS lookup produced an answer; same numbers as <c>FlashLookupKind</c>.</summary>
public enum LookupKind : uint
{
    /// <summary>On-device text translation.</summary>
    Translate = 1,
    /// <summary>System dictionary definition lookup.</summary>
    Define = 2,
}

/// <summary>Outcome of an OS lookup reported by the app; same numbers as <c>FlashLookupStatus</c>.</summary>
public enum LookupStatus : uint
{
    /// <summary>Result holds the translation or definition.</summary>
    Ok = 0,
    /// <summary>Define: no active dictionary has the term.</summary>
    NoResult = 1,
    /// <summary>Translate: a language of the pair is not downloaded.</summary>
    NotInstalled = 2,
    /// <summary>Translate: the pair is not available.</summary>
    Unsupported = 3,
    /// <summary>Translate: already in target language and no secondary language set.</summary>
    SameLanguage = 4,
    /// <summary>Translate: source language could not be identified.</summary>
    Undetected = 5,
    /// <summary>Input exceeds the app's limit for this kind.</summary>
    TooLong = 6,
    /// <summary>OS service failed.</summary>
    Failed = 7,
}

/// <summary>One lookup answer sent to <see cref="Core.LookupAnswer"/>.</summary>
public sealed record LookupAnswer(
    LookupKind Kind,
    LookupStatus Status,
    string Source,
    string Result = "",
    string Term = "",
    string FromName = "",
    string ToName = "");

public sealed partial class Core
{
    /// <summary>Stores a RAM-only Translate or Define Word answer and marks the matching lookup scope stale.</summary>
    public unsafe void LookupAnswer(LookupAnswer answer)
    {
        ArgumentNullException.ThrowIfNull(answer);
        var srcBytes = EncodeUtf8(answer.Source);
        var resBytes = EncodeUtf8(answer.Result);
        var termBytes = EncodeUtf8(answer.Term);
        var fromBytes = EncodeUtf8(answer.FromName);
        var toBytes = EncodeUtf8(answer.ToName);

        fixed (byte* srcPtr = srcBytes)
        fixed (byte* resPtr = resBytes)
        fixed (byte* termPtr = termBytes)
        fixed (byte* fromPtr = fromBytes)
        fixed (byte* toPtr = toBytes)
        {
            var raw = new FlashLookupAnswer
            {
                struct_size = (uint)sizeof(FlashLookupAnswer),
                kind = (uint)answer.Kind,
                status = (uint)answer.Status,
                reserved = 0,
                source = MakeStr(srcPtr, srcBytes.Length),
                result = MakeStr(resPtr, resBytes.Length),
                term = MakeStr(termPtr, termBytes.Length),
                from_name = MakeStr(fromPtr, fromBytes.Length),
                to_name = MakeStr(toPtr, toBytes.Length),
            };
            FlashError* err = null;
            using var lease = Acquire();
            var status = NativeMethods.flash_lookup_answer(lease.Raw, &raw, &err);
            FlashException.Check(status, err);
        }
    }

    /// <summary>Drops both stored lookup answers and bumps both generations.</summary>
    public unsafe void ClearLookups()
    {
        FlashError* err = null;
        using var lease = Acquire();
        var status = NativeMethods.flash_lookup_clear(lease.Raw, &err);
        FlashException.Check(status, err);
    }

    private static byte[] EncodeUtf8(string value) =>
        string.IsNullOrEmpty(value) ? [] : Encoding.UTF8.GetBytes(value);

    private static unsafe FlashStr MakeStr(byte* ptr, int len) =>
        len == 0 ? new FlashStr { ptr = null, len = 0 } : new FlashStr { ptr = ptr, len = (nuint)len };
}
