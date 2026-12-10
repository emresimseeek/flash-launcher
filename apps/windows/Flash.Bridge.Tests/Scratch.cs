namespace Flash.Bridge.Tests;

/// <summary>
/// A test folder under the test binary's <c>test-tmp</c>, removed on <see cref="Dispose"/>. The first use per process sweeps folders older than 30 minutes: one C# test process runs at a time
/// in the gate, so an old folder belongs to a test that died.
/// </summary>
internal sealed class Scratch : IDisposable
{
    private static readonly Lock _gate = new();
    private static readonly List<Scratch> _held = [];
    private static bool _swept;

    internal static string Root { get; } = System.IO.Path.Combine(AppContext.BaseDirectory, "test-tmp");

    internal Scratch(string name)
    {
        SweepOnce();
        Path = System.IO.Path.Combine(Root, $"{name}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(Path);
    }

    internal string Path { get; }

    public void Dispose()
    {
        try
        {
            Directory.Delete(Path, recursive: true);
        }
        catch (IOException)
        {
        }
        catch (UnauthorizedAccessException)
        {
        }
    }

    /// <summary>A fresh folder for the older helpers that hand out a plain path; removed when the process exits.</summary>
    internal static string HeldDirectory(string name)
    {
        var scratch = new Scratch(name);
        lock (_gate)
        {
            if (_held.Count == 0)
            {
                AppDomain.CurrentDomain.ProcessExit += (_, _) =>
                {
                    lock (_gate)
                    {
                        foreach (var s in _held)
                        {
                            s.Dispose();
                        }
                    }
                };
            }

            _held.Add(scratch);
        }

        return scratch.Path;
    }

    private static void SweepOnce()
    {
        lock (_gate)
        {
            if (_swept)
            {
                return;
            }

            _swept = true;
        }

        if (!Directory.Exists(Root))
        {
            return;
        }

        var cutoff = DateTime.UtcNow.AddMinutes(-30);
        foreach (var dir in Directory.GetDirectories(Root))
        {
            if (Directory.GetLastWriteTimeUtc(dir) < cutoff)
            {
                try
                {
                    Directory.Delete(dir, recursive: true);
                }
                catch (IOException)
                {
                }
                catch (UnauthorizedAccessException)
                {
                }
            }
        }
    }
}
