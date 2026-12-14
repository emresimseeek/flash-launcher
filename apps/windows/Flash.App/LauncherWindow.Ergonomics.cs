using Flash.Kit.Launcher;

namespace Flash.App;

/// <summary>The launcher's part of the v0.1.4 ergonomics: what Esc does, and which app the panel was shown over.</summary>
public sealed partial class LauncherWindow
{
    /// <summary><c>launcher.escape_behavior</c>; the app sets it when the section changes.</summary>
    internal EscapeBehavior EscapeBehavior { get; set; } = EscapeBehavior.Back;

    /// <summary>The process of the window the panel was last shown over (0 for none or Flash itself): a paste
    /// started while Flash is still in front goes there.</summary>
    internal uint ShownOverProcess => _frontProcess;

    /// <summary>The top-level window that was in front when the launcher showed, or 0 (Search Menu Items reads its menus).</summary>
    internal nint ShownOverWindow => _frontWindow;

    /// <summary>A Quicklink favicon arrived: the shown rows are filled again so it replaces the link symbol at once.</summary>
    internal void IconsReady()
    {
        _shown.Clear();
        Render();
    }
}
