using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;

namespace Flash.Kit.Tests;

/// <summary>
/// Under NativeAOT a value out of a resource dictionary may not surface as its projected type, and a direct
/// cast on it threw at startup in the packaged app. The lookups must test the type instead; a text scan of
/// the app's C# catches a cast before it ships, since no window exists in these tests.
/// </summary>
public sealed partial class ResourceLookupScanTests
{
    [Fact]
    public void NoResourceLookupIsCastDirectly()
    {
        var problems = new List<string>();
        foreach (var file in AppFiles())
        {
            var lines = File.ReadAllLines(file);
            for (var i = 0; i < lines.Length; i++)
            {
                if (CastLookup().IsMatch(lines[i]))
                {
                    problems.Add($"{Path.GetFileName(file)}:{i + 1}: casts a resource lookup");
                }
                // Reading a font family out of the resources threw in the packaged app even behind a type
                // test; code builds it from the family token instead.
                if (lines[i].Contains("Resources", StringComparison.Ordinal) && lines[i].Contains("FontFamily", StringComparison.Ordinal))
                {
                    problems.Add($"{Path.GetFileName(file)}:{i + 1}: reads a font family from the resources");
                }
            }
        }
        Assert.True(problems.Count == 0, string.Join('\n', problems));
    }

    [Theory]
    [InlineData("var b = (Brush)Application.Current.Resources[key];", true)]
    [InlineData("var f = ( FontFamily ) Root.Resources [\"k\"];", true)]
    [InlineData("Application.Current.Resources.TryGetValue(key, out var v) && v is Brush b", false)]
    [InlineData("var n = (int)count;", false)]
    public void TheScanSeesACastLookup(string line, bool flagged) => Assert.Equal(flagged, CastLookup().IsMatch(line));

    private static IEnumerable<string> AppFiles([CallerFilePath] string self = "")
    {
        var root = Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, ".."));
        return new[] { "Flash.App", "Flash.Kit" }
            .SelectMany(project => Directory.EnumerateFiles(Path.Combine(root, project), "*.cs", SearchOption.AllDirectories))
            .Where(f => !f.Contains($"{Path.DirectorySeparatorChar}bin{Path.DirectorySeparatorChar}", StringComparison.Ordinal)
                && !f.Contains($"{Path.DirectorySeparatorChar}obj{Path.DirectorySeparatorChar}", StringComparison.Ordinal));
    }

    [GeneratedRegex(@"\(\s*[A-Z][\w.]*\s*\)\s*[\w.]*Resources\s*\[")]
    private static partial Regex CastLookup();
}
