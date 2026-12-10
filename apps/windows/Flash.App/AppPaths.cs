using Flash.Kit.Support;
using Windows.Storage;

namespace Flash.App;

/// <summary>The package's own folders: kept across updates and removed with the app.</summary>
internal static class AppPaths
{
    /// <summary>The package folders, replaced by the launch switches when given.</summary>
    public static DataPaths Resolve(LaunchSwitches switches)
    {
        var data = ApplicationData.Current;
        return DataPaths.Resolve(data.LocalFolder.Path, data.LocalCacheFolder.Path, switches);
    }
}
