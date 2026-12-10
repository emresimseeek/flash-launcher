using Flash.Kit.Keys;
using Flash.Kit.Support;

namespace Flash.App.Platform;

/// <summary>The password question for the expansion job: asked on the automation thread, answered on
/// the clipboard thread.</summary>
internal sealed class UiaPasswordFieldProbe(UiaThread uia, ClipboardThread clipboard) : IPasswordFieldProbe
{
    public void Ask(Action<bool?> answer)
    {
        if (!uia.Ask(result =>
        {
            if (!clipboard.Post(() => answer(result)))
            {
                AppLog.Info("password answer dropped: the clipboard thread stopped");
            }
        }))
        {
            answer(null);
        }
    }
}
