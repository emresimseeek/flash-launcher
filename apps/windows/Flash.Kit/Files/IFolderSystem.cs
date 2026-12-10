namespace Flash.Kit.Files;

/// <summary>One entry of a folder listing: its name and what the listing itself says about it, with no
/// open of the entry.</summary>
/// <param name="Name">The long name as listed.</param>
/// <param name="Attributes">The listing's file attributes.</param>
/// <param name="ReparseTag">The reparse tag when <see cref="Attributes"/> carries the reparse-point bit, else 0.</param>
public readonly record struct FolderEntry(string Name, uint Attributes, uint ReparseTag)
{
    /// <summary>The directory attribute.</summary>
    public const uint DirectoryBit = 0x10;

    /// <summary>The reparse-point attribute.</summary>
    public const uint ReparsePointBit = 0x400;

    /// <summary>The attribute of an entry with no physical copy here: opening it fetches from a remote store.</summary>
    public const uint RecallOnOpenBit = 0x40000;

    /// <summary>The tag bit of a reparse point that names another entity (junctions, links, mount points).</summary>
    public const uint NameSurrogateBit = 0x20000000;

    /// <summary>A folder.</summary>
    public bool IsDirectory => (Attributes & DirectoryBit) != 0;

    /// <summary>A junction, link or mount point: the walk lists it as a leaf and never enters it. A cloud
    /// folder is a reparse point too, but without the name-surrogate bit, and the walk enters it.</summary>
    public bool IsLink => (Attributes & ReparsePointBit) != 0 && (ReparseTag & NameSurrogateBit) != 0;

    /// <summary>A virtual entry: any handle on it may fetch it from a remote store.</summary>
    public bool IsVirtual => (Attributes & RecallOnOpenBit) != 0;
}

/// <summary>Whether a folder can be watched right now.</summary>
public enum Reach
{
    /// <summary>The folder exists.</summary>
    Present,
    /// <summary>Its volume answers and the folder is missing.</summary>
    Gone,
    /// <summary>Its volume does not answer: not mounted, unplugged, or the network is down.</summary>
    Unreachable,
}

/// <summary>What kind of volume holds a root.</summary>
public enum VolumeKind
{
    /// <summary>A fixed disk or anything else that stays.</summary>
    Fixed,
    /// <summary>Removable media, such as a USB stick.</summary>
    Removable,
    /// <summary>A network share or mapped drive.</summary>
    Network,
}

/// <summary>The file system as the watch plan sees it: listings and existence, never a file's contents.</summary>
public interface IFolderSystem
{
    /// <summary>The folders directly in <paramref name="folder"/> (no "." or ".."), or null with the OS
    /// error number when it cannot be listed.</summary>
    IReadOnlyList<FolderEntry>? Folders(string folder, out int error);

    /// <summary>The listing entry of one path, or null when nothing is there.</summary>
    FolderEntry? Entry(string path);

    /// <summary>Whether the folder is there, gone from a volume that answers, or on one that does not.</summary>
    Reach Reach(string folder);

    /// <summary>The kind of volume the folder is on.</summary>
    VolumeKind Volume(string folder);
}
