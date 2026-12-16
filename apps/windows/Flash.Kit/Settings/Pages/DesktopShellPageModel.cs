using Flash.Kit.DesktopShell;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>Desktop Shell: Flash Dock, Flash Top Bar, Flash Island and Windows taskbar integration.</summary>
public sealed class DesktopShellPageModel : PageModel
{
    /// <summary>Core sections whose changes reload this page.</summary>
    public static readonly string[] Sections = ["desktop_shell"];

    private readonly DesktopShellSession? _shell;

    /// <summary>Creates the Desktop Shell page model over the running shell session, when available.</summary>
    public DesktopShellPageModel(ICoreClient core, SettingsServices services)
        : base(core)
    {
        _shell = services.DesktopShell;
        if (_shell is not null)
        {
            _shell.Changed += OnShellChanged;
        }
    }

    /// <summary>The live desktop shell session, or null when running without the shell.</summary>
    public DesktopShellSession? DesktopShell => _shell;

    /// <summary>Whether Desktop Shell controls are available in this run.</summary>
    public bool IsAvailable => _shell is not null;

    /// <inheritdoc />
    public override void Reload() => RaiseChanged();

    /// <inheritdoc />
    protected override void Released()
    {
        if (_shell is not null)
        {
            _shell.Changed -= OnShellChanged;
        }
    }

    private void OnShellChanged() => RaiseChanged();
}
