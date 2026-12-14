using Flash.App.Launcher;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage;
using Windows.Storage.FileProperties;

namespace Flash.App.DesktopShell;

/// <summary>
/// The dock's icons: an app the launcher knows uses the icon file the launcher already drew; any other program,
/// shortcut or folder gets the shell's own thumbnail of its file. Each picture is loaded once per key and size and
/// kept for the dock's life; a file that has none leaves the slot's symbol showing.
/// </summary>
internal sealed class DockIcons(Func<DockItem, string?> iconFile)
{
    private readonly Dictionary<string, ImageSource?> _cache = [];
    private readonly Dictionary<string, List<Image>> _waiting = [];

    /// <summary>Sets <paramref name="image"/> to <paramref name="item"/>'s icon now, or once it is loaded.</summary>
    public void Apply(Image image, DockItem item, int pixels)
    {
        var key = $"{item.Key}|{pixels}";
        if (_cache.TryGetValue(key, out var source))
        {
            image.Source = source;
            return;
        }
        if (_waiting.TryGetValue(key, out var waiting))
        {
            waiting.Add(image);
            return;
        }
        _waiting[key] = [image];
        _ = LoadAsync(key, item, pixels);
    }

    private async Task LoadAsync(string key, DockItem item, int pixels)
    {
        ImageSource? source = null;
        try
        {
            if (iconFile(item) is { } file && File.Exists(file))
            {
                source = new BitmapImage(new Uri(file)) { DecodePixelWidth = pixels };
            }
            else if (PathOf(item) is { } path)
            {
                source = await ThumbnailAsync(path, item.Kind == DockItemKind.Stack, pixels);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Info($"dock icon not loaded kind={e.GetType().Name}");
        }
        _cache[key] = source;
        if (_waiting.Remove(key, out var images))
        {
            foreach (var image in images)
            {
                image.Source = source;
            }
        }
    }

    // The file the shell can draw: the slot's own target, or the program behind a running app's first window.
    private static string? PathOf(DockItem item)
    {
        if (item.Kind == DockItemKind.Stack)
        {
            return item.Target;
        }
        if (item.Kind != DockItemKind.App)
        {
            return null;
        }
        if (DockKeys.AppIdOf(item.Target) is null && Path.IsPathFullyQualified(item.Target))
        {
            return item.Target;
        }
        return item.Windows.Count > 0 ? item.Windows[0].ExePath : null;
    }

    private static async Task<ImageSource?> ThumbnailAsync(string path, bool folder, int pixels)
    {
        IStorageItemProperties storage = folder
            ? await StorageFolder.GetFolderFromPathAsync(path)
            : await StorageFile.GetFileFromPathAsync(path);
        using var thumbnail = await storage.GetThumbnailAsync(ThumbnailMode.SingleItem, (uint)Math.Max(1, pixels), ThumbnailOptions.UseCurrentScale);
        return thumbnail is null ? null : await MediaArt.SourceAsync(thumbnail, pixels);
    }
}
