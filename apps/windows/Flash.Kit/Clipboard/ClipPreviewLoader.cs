namespace Flash.Kit.Clipboard;

/// <summary>
/// Reads the inspector's clips one at a time and keeps the recent ones, as the Mac app's studio does. Arrowing
/// through the history asks for a clip per key press: one read runs at a time, a request made while it runs takes
/// the place of the one waiting, so the next read is always the latest clip asked for, and a read that ends after
/// the selection moved on fills the cache without being shown. Every member runs on the UI thread; only the read
/// itself runs in the background.
/// </summary>
public sealed class ClipPreviewLoader
{
    /// <summary>How many read clips are kept, the least recently shown going first.</summary>
    public const int Capacity = 32;

    private readonly Func<string, ClipRead?> _read;
    private readonly Action<Action> _runInBackground;
    private readonly Action<Action> _post;
    private readonly Dictionary<string, LinkedListNode<(string Id, ClipRead Read)>> _cache = new(StringComparer.Ordinal);
    private readonly LinkedList<(string Id, ClipRead Read)> _recent = new();
    private string? _wanted;
    private string? _reading;
    private int _readingGeneration;
    private string? _waiting;
    private int _generation;

    /// <summary>A loader over <paramref name="read"/>, which may block on the disk and returns null when the clip
    /// cannot be read; <paramref name="runInBackground"/> runs it off the UI thread and <paramref name="post"/> hands
    /// its answer back.</summary>
    public ClipPreviewLoader(Func<string, ClipRead?> read, Action<Action> runInBackground, Action<Action> post)
    {
        _read = read;
        _runInBackground = runInBackground;
        _post = post;
    }

    /// <summary>The clip last asked for has been read: its id and content.</summary>
    public event Action<string, ClipRead>? Ready;

    /// <summary>The clip's content when it is kept; otherwise null, and its read starts, or waits for the one
    /// running.</summary>
    public ClipRead? Request(string id)
    {
        _wanted = id;
        if (_cache.TryGetValue(id, out var node))
        {
            _waiting = null;
            Touch(node);
            return node.Value.Read;
        }
        if (_reading is null)
        {
            Start(id);
        }
        else
        {
            // The running read already answers this clip, unless a clear made its answer one to drop.
            _waiting = _reading == id && _readingGeneration == _generation ? null : id;
        }
        return null;
    }

    /// <summary>No clip is wanted now (the selection is no clip); a running read still ends into the cache.</summary>
    public void Forget()
    {
        _wanted = null;
        _waiting = null;
    }

    /// <summary>The panel hid or left the history: the kept clips go, and a running read's answer is dropped.</summary>
    public void Clear()
    {
        _generation++;
        _cache.Clear();
        _recent.Clear();
        _wanted = null;
        _waiting = null;
    }

    // The answer comes back even when the read throws, or the loader would wait on it for good.
    private void Start(string id)
    {
        _reading = id;
        var generation = _readingGeneration = _generation;
        _runInBackground(() =>
        {
            ClipRead? read = null;
            try
            {
                read = _read(id);
            }
            finally
            {
                _post(() => Finished(id, read, generation));
            }
        });
    }

    private void Finished(string id, ClipRead? read, int generation)
    {
        _reading = null;
        if (generation == _generation && read is not null)
        {
            Store(id, read);
            if (id == _wanted)
            {
                Ready?.Invoke(id, read);
            }
        }
        if (_waiting is { } next)
        {
            _waiting = null;
            Start(next);
        }
    }

    private void Store(string id, ClipRead read)
    {
        if (_cache.TryGetValue(id, out var old))
        {
            _recent.Remove(old);
        }
        _cache[id] = _recent.AddFirst((id, read));
        if (_recent.Count > Capacity && _recent.Last is { } oldest)
        {
            _recent.RemoveLast();
            _ = _cache.Remove(oldest.Value.Id);
        }
    }

    private void Touch(LinkedListNode<(string Id, ClipRead Read)> node)
    {
        _recent.Remove(node);
        _recent.AddFirst(node);
    }
}
