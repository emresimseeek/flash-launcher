namespace Flash.Kit.Files;

/// <summary>Short aliases (eight characters, a dot, three) to long names.</summary>
public interface ILongNames
{
    /// <summary>The long form of an existing path, spelled with no added prefix; null when it cannot be
    /// read (the path is gone, or a parent cannot be listed).</summary>
    string? Expand(string path);
}
