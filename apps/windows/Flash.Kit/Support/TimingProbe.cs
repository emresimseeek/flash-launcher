using System.Diagnostics;

namespace Flash.Kit.Support;

/// <summary>
/// Timing mode: one line per event in the file the test harness named, stamped with the performance
/// counter, which reads the same across processes. No line carries a name, id, path, query or combo.
/// </summary>
public sealed class TimingProbe : IDisposable
{
    private readonly StreamWriter? _writer;
    private bool _disposed;

    private TimingProbe(StreamWriter? writer) => _writer = writer;

    /// <summary>A probe that writes nothing (normal launches).</summary>
    public static TimingProbe Off { get; } = new(null);

    /// <summary>Whether timing mode is on.</summary>
    public bool IsOn => _writer is not null;

    /// <summary>Opens <paramref name="path"/> for appending, or returns <see cref="Off"/> when null.</summary>
    public static TimingProbe Open(string? path)
    {
        if (path is null)
        {
            return Off;
        }
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        var stream = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
        return new TimingProbe(new StreamWriter(stream) { AutoFlush = true });
    }

    /// <summary>The counter now.</summary>
    public static long Now() => Stopwatch.GetTimestamp();

    /// <summary>The counter's ticks per second.</summary>
    public static long Frequency => Stopwatch.Frequency;

    /// <summary>Writes one line; the harness reads the file while the app runs, so every line is flushed.</summary>
    public void Line(string text)
    {
        if (_writer is null)
        {
            return;
        }
        lock (_writer)
        {
            // XAML callbacks can still fire while the app quits, after the file is closed.
            if (!_disposed)
            {
                _writer.WriteLine(text);
            }
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_writer is null)
        {
            return;
        }
        lock (_writer)
        {
            if (!_disposed)
            {
                _disposed = true;
                _writer.Dispose();
            }
        }
    }
}
