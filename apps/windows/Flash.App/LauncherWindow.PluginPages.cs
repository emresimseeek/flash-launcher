using Microsoft.UI.Xaml.Input;

namespace Flash.App;

public sealed partial class LauncherWindow
{
    // The glyph takes no focus, so the field keeps the caret and the next keystroke searches the page below.
    private void OnHeaderBackTapped(object sender, TappedRoutedEventArgs e)
    {
        if (_session?.LeavePluginPage() == true)
        {
            e.Handled = true;
        }
    }
}
