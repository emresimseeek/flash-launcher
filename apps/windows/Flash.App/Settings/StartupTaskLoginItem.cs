using Flash.Kit.Settings;
using Flash.Kit.Support;
using Windows.ApplicationModel;

namespace Flash.App.Settings;

/// <summary>The package's login task. From a packaged desktop app the enable request shows no prompt,
/// and a task the user turned off in Windows cannot be turned on again from here.</summary>
internal sealed class StartupTaskLoginItem : ILoginItem
{
    private const string TaskId = "FlashStartup";

    public async Task<LoginState> StateAsync()
    {
        try
        {
            return (LoginState)(int)(await StartupTask.GetAsync(TaskId)).State;
        }
        catch (Exception e)
        {
            AppLog.Warn($"login task not read hr=0x{e.HResult:X8}");
            return LoginState.Unavailable;
        }
    }

    public async Task<LoginState> EnableAsync()
    {
        try
        {
            return (LoginState)(int)await (await StartupTask.GetAsync(TaskId)).RequestEnableAsync();
        }
        catch (Exception e)
        {
            AppLog.Warn($"login task not enabled hr=0x{e.HResult:X8}");
            return LoginState.Unavailable;
        }
    }

    public async Task<LoginState> DisableAsync()
    {
        try
        {
            var task = await StartupTask.GetAsync(TaskId);
            task.Disable();
            return (LoginState)(int)task.State;
        }
        catch (Exception e)
        {
            AppLog.Warn($"login task not disabled hr=0x{e.HResult:X8}");
            return LoginState.Unavailable;
        }
    }
}
