using System.Diagnostics;
using System.Text;

namespace Flash.UiTests;

/// <summary>
/// The folders every Flash of a test run indexes, generated under the run's scratch folder and nowhere
/// else: no launch ever indexes the owner's files. Every name starts with "flfx", which no query of the
/// earlier steps matches.
/// </summary>
internal static class FileFixture
{
    /// <summary>Children of the large fixture that the walk enters.</summary>
    public const int Children = 50;

    /// <summary>Entries in each of those children.</summary>
    public const int PerChild = 2000;

    /// <summary>Entries in each child the walk never enters.</summary>
    public const int PerSkipped = 100;

    /// <summary>The children that must never be found, each with <see cref="PerSkipped"/> entries.</summary>
    public static readonly string[] Skipped = ["node_modules", ".git", "AppData", ".hidden"];

    // Turkish and accented letters among the names, so the index's matching is tried on them too.
    private static readonly string[] _words = ["flfx", "çiçek", "ağaç", "şehir", "ılık", "öykü", "über", "café", "naïve", "İzmir"];

    /// <summary>The small fixture's folder (200 entries in 5 children), made if missing.</summary>
    public static string Small(string scratch)
    {
        var root = Path.Combine(scratch, "flfx-small");
        if (Directory.Exists(root))
        {
            return root;
        }
        for (var c = 0; c < 5; c++)
        {
            var child = Path.Combine(root, $"flfxsmall{c}");
            Directory.CreateDirectory(child);
            for (var i = 0; i < 39; i++)
            {
                File.WriteAllBytes(Path.Combine(child, $"flfxsmall{c}f{i:D2}.txt"), []);
            }
        }
        return root;
    }

    /// <summary>The large fixture, generated once; returns its root and what generating it took.</summary>
    /// <param name="scratch">The run's scratch folder.</param>
    /// <param name="admitted">Entries the core's default rules index: folders and files in the entered
    /// children, the junction (one leaf) and the long subtrees; skipped folders are not listed.</param>
    /// <param name="ms">Generation time.</param>
    public static string Large(string scratch, out long admitted, out long ms)
    {
        var watch = Stopwatch.StartNew();
        var root = Path.Combine(scratch, "flfx-large");
        admitted = 0;
        for (var c = 0; c < Children; c++)
        {
            var child = Path.Combine(root, $"flfxchild{c:D2}");
            Directory.CreateDirectory(child);
            admitted++;
            // 2000 entries: 20 folders of 99 files each, so every child has depth and breadth.
            for (var d = 0; d < 20; d++)
            {
                var folder = Path.Combine(child, $"flfxc{c:D2}d{d:D2}{_words[(c + d) % _words.Length]}");
                Directory.CreateDirectory(folder);
                admitted++;
                for (var f = 0; f < PerChild / 20 - 1; f++)
                {
                    File.WriteAllBytes(Path.Combine(folder, $"flfxc{c:D2}d{d:D2}f{f:D2}{_words[f % _words.Length]}.txt"), []);
                    admitted++;
                }
            }
        }
        foreach (var name in Skipped)
        {
            var child = Path.Combine(root, name);
            // The walk neither lists nor enters a skipped folder.
            Directory.CreateDirectory(child);
            for (var i = 0; i < PerSkipped; i++)
            {
                File.WriteAllBytes(Path.Combine(child, $"flfxskipped{Clean(name)}{i:D3}.txt"), []);
            }
        }
        // A skip name below an entered child, so its events reach a watch and are dropped by name.
        var nested = Path.Combine(root, "flfxchild00", "node_modules");
        Directory.CreateDirectory(nested);
        File.WriteAllBytes(Path.Combine(nested, "flfxnestedskipped.txt"), []);
        // A junction to the first child: one row, nothing below it.
        var target = Path.Combine(root, "flfxchild01");
        var junction = Path.Combine(root, "flfxjunction");
        Junction(junction, target);
        admitted++;
        admitted += LongTree(root, "flfxlong260", 300 / 40);
        admitted += LongTree(root, "flfxlong4096", 4200 / 40);
        watch.Stop();
        ms = watch.ElapsedMilliseconds;
        return root;
    }

    /// <summary>The scratch config's [files] roots line for these roots (backslashes escaped).</summary>
    public static string RootsSection(params string[] roots) =>
        "[files]\nroots = [" + string.Join(", ", roots.Select(r => "\"" + r.Replace("\\", "\\\\", StringComparison.Ordinal) + "\"")) + "]\n";

    /// <summary>Writes the roots into the data folder's config.toml: added when it has no [files]
    /// section, the section's roots line replaced when it has one.</summary>
    public static void WriteRoots(string data, params string[] roots)
    {
        Directory.CreateDirectory(data);
        var config = Path.Combine(data, "config.toml");
        if (!File.Exists(config))
        {
            // The core writes its commented default file only when there is none, and steps edit
            // those default lines (the appearance, the launcher combo): so the real core makes the
            // file first and the roots go into it.
            using (new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = data, OnEvent = _ => { } }))
            {
            }
        }
        var text = File.Exists(config) ? File.ReadAllText(config) : "";
        var lines = text.Split('\n').ToList();
        var section = lines.FindIndex(l => l.Trim() == "[files]");
        var line = RootsSection(roots).Split('\n')[1];
        if (section < 0)
        {
            text = text.TrimEnd('\n') + (text.Length > 0 ? "\n\n" : "") + RootsSection(roots);
        }
        else
        {
            var at = lines.FindIndex(section + 1, l => l.TrimStart().StartsWith("roots", StringComparison.Ordinal) || l.TrimStart().StartsWith('['));
            if (at >= 0 && lines[at].TrimStart().StartsWith("roots", StringComparison.Ordinal))
            {
                lines[at] = line;
            }
            else
            {
                lines.Insert(section + 1, line);
            }
            text = string.Join('\n', lines);
        }
        File.WriteAllText(config, text, new UTF8Encoding(false));
    }

    /// <summary>Whether a config already names its own file roots: an uncommented roots line in its
    /// [files] section (the core's own file lists every key there commented out).</summary>
    public static bool HasRoots(string data)
    {
        var config = Path.Combine(data, "config.toml");
        if (!File.Exists(config))
        {
            return false;
        }
        var inFiles = false;
        foreach (var line in File.ReadAllLines(config).Select(l => l.Trim()))
        {
            if (line.StartsWith('['))
            {
                inFiles = line == "[files]";
            }
            else if (inFiles && line.StartsWith("roots", StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    // A chain of 40-character folders under a 2-folder spread, so the deepest path passes the length.
    private static long LongTree(string root, string name, int depth)
    {
        var at = Path.Combine(root, name);
        Directory.CreateDirectory(at);
        long made = 1;
        for (var i = 0; i < depth; i++)
        {
            at = Path.Combine(at, $"flfx{name[4..]}seg{i:D3}" + new string('x', 40 - 10 - name.Length + 4));
            Directory.CreateDirectory(at);
            made++;
        }
        File.WriteAllBytes(Path.Combine(at, $"{name}leaf.txt"), []);
        return made + 1;
    }

    /// <summary>Removes the fixture's junction under a scratch folder, if any: the framework's recursive
    /// delete treats a junction as a volume mount point and is refused for a standard user.</summary>
    public static void DropJunctions(string scratch)
    {
        var junction = Path.Combine(scratch, "flfx-large", "flfxjunction");
        if (Directory.Exists(junction))
        {
            Directory.Delete(junction);
        }
    }

    private static string Clean(string name) => name.TrimStart('.').ToLowerInvariant();

    private static void Junction(string junction, string target)
    {
        if (Directory.Exists(junction))
        {
            return;
        }
        // mklink /J needs no elevation; it is the shell's own command, run on two scratch paths.
        using var process = Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{junction}\" \"{target}\"")
        {
            CreateNoWindow = true,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        })!;
        process.WaitForExit(10_000);
        if (process.ExitCode != 0 || !Directory.Exists(junction))
        {
            throw new InvalidOperationException($"the fixture junction could not be made (exit {process.ExitCode})");
        }
    }
}
