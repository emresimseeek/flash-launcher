namespace Flash.Kit.Files;

/// <summary>The ready line's file fields: a test run reads them before its first step, so a launch that
/// would index anything outside its scratch folder fails before it runs.</summary>
public static class FilesReady
{
    /// <summary>"files=on|off files_roots=n files_scratch=0|1 files_source=watch|none".</summary>
    /// <param name="on">Whether file search runs (watch plan and scans).</param>
    /// <param name="roots">The effective roots.</param>
    /// <param name="scratch">The run's scratch folder, or null outside a test run.</param>
    /// <param name="source">What follows changes.</param>
    /// <remarks>Roots that could not be read (null) count as outside the scratch folder: the core still
    /// indexes whatever it holds, so an unreadable list never passes the check.</remarks>
    public static string Fields(bool on, RootSet? roots, string? scratch, string source) =>
        $"files={(on ? "on" : "off")} files_roots={(roots is null ? "unknown" : roots.Roots.Count)} files_scratch={(roots is not null && InScratch(roots, scratch) ? 1 : 0)} files_source={source}";

    /// <summary>True when every root lies inside the scratch folder (no root at all indexes nothing).</summary>
    public static bool InScratch(RootSet roots, string? scratch)
    {
        if (roots.Roots.Count == 0)
        {
            return true;
        }
        if (string.IsNullOrEmpty(scratch))
        {
            return false;
        }
        var key = EffectiveRoots.FolderKey(scratch.TrimEnd('\\', '/'));
        return roots.Roots.All(r =>
        {
            var root = EffectiveRoots.FolderKey(r);
            return root.Length > key.Length && EffectiveRoots.IsUnder(root, key);
        });
    }
}
