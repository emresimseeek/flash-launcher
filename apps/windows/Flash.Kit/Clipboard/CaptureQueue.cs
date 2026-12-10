using System.Text;
using Flash.Core;

namespace Flash.Kit.Clipboard;

/// <summary>What one capture read; the bytes are copied out, so the clipboard is already closed.</summary>
public sealed class CapturedClip
{
    /// <summary>The kind word of the timing line.</summary>
    public string Kind { get; init; } = "-";

    /// <summary>The content for the core, or null when it is a bitmap still to convert or nothing.</summary>
    public ClipContent? Content { get; init; }

    /// <summary>A device-independent bitmap the worker converts to PNG.</summary>
    public byte[]? Dib { get; init; }

    /// <summary>The bytes read, for the size bucket only.</summary>
    public long Bytes { get; init; }

    /// <summary>Why it is not passed on, or none.</summary>
    public SkipReason Skipped { get; init; }

    /// <summary>The copy's source identity, read at the update; never logged.</summary>
    public string? Source { get; init; }

    /// <summary>The clock of the update that started the capture.</summary>
    public long UpdateStamp { get; init; }

    /// <summary>The clock when the quiet window ended and the capture began, so a read's cost is
    /// measured without the wait.</summary>
    public long CaptureStamp { get; init; }

    /// <summary>The clock when the clipboard opened for the read, or 0 when it never did.</summary>
    public long OpenStamp { get; init; }

    /// <summary>The clock when the clipboard-thread read ended.</summary>
    public long ReadStamp { get; init; }
}

/// <summary>
/// The capture worker's queue: one capture runs at a time and one waits, the newest replacing the one
/// waiting, so a burst of copies never piles up work and the latest copy is never lost.
/// </summary>
public sealed class CaptureQueue(Action<Action> startWorker, Action<CapturedClip> process)
{
    private readonly object _gate = new();
    private bool _running;
    private CapturedClip? _waiting;

    /// <summary>How many waiting captures a newer one replaced.</summary>
    public int Replaced { get; private set; }

    /// <summary>Hands a capture to the worker.</summary>
    public void Submit(CapturedClip clip)
    {
        lock (_gate)
        {
            if (_running)
            {
                if (_waiting is not null)
                {
                    Replaced++;
                }
                _waiting = clip;
                return;
            }
            _running = true;
        }
        startWorker(() => Drain(clip));
    }

    private void Drain(CapturedClip first)
    {
        var next = first;
        while (next is not null)
        {
            process(next);
            lock (_gate)
            {
                next = _waiting;
                _waiting = null;
                if (next is null)
                {
                    _running = false;
                }
            }
        }
    }
}

/// <summary>Parses the CF_HDROP block: the 20-byte header, then a double-NUL list of wide names.</summary>
public static class DropFiles
{
    /// <summary>The most paths one copy may carry.</summary>
    public const int MaxPaths = 4096;

    /// <summary>The paths, or null when the block is malformed, not wide, or a path holds a line break;
    /// <paramref name="tooMany"/> says the list passed <see cref="MaxPaths"/>.</summary>
    public static IReadOnlyList<string>? Parse(ReadOnlySpan<byte> block, out bool tooMany)
    {
        tooMany = false;
        if (block.Length < 20)
        {
            return null;
        }
        var offset = BitConverter.ToUInt32(block);
        var wide = BitConverter.ToUInt32(block[16..]) != 0;
        if (!wide || offset < 20 || offset >= block.Length)
        {
            return null;
        }
        var list = block[(int)offset..];
        var paths = new List<string>();
        var start = 0;
        for (var i = 0; i + 1 < list.Length; i += 2)
        {
            if (list[i] != 0 || list[i + 1] != 0)
            {
                continue;
            }
            if (i == start)
            {
                return paths;
            }
            var path = Encoding.Unicode.GetString(list[start..i]);
            if (path.Contains('\n') || path.Contains('\r'))
            {
                return null;
            }
            if (paths.Count == MaxPaths)
            {
                tooMany = true;
                return null;
            }
            paths.Add(path);
            start = i + 2;
        }
        // No terminating empty name inside the block.
        return null;
    }
}
