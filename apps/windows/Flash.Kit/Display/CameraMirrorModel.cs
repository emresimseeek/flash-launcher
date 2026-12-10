using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Preview frame mask shape for the Quick Camera Mirror HUD.</summary>
public enum CameraMirrorShape
{
    /// <summary>Rounded rectangle preview frame.</summary>
    RoundedRect,

    /// <summary>Circular portrait preview frame.</summary>
    Circle,
}

/// <summary>Preview size preset for the Quick Camera Mirror HUD.</summary>
public enum CameraMirrorSize
{
    /// <summary>Compact 240x240 preview.</summary>
    Compact,

    /// <summary>Medium 320x320 preview.</summary>
    Medium,

    /// <summary>Wide 400x260 preview.</summary>
    Wide,
}

/// <summary>Result of requesting camera capture access.</summary>
public enum CameraMirrorPermission
{
    /// <summary>Camera capture started successfully.</summary>
    Authorized,

    /// <summary>Camera access was denied by Windows privacy settings.</summary>
    Denied,

    /// <summary>No camera device is available on this machine.</summary>
    Unavailable,
}

/// <summary>Lifecycle state of the Camera Mirror capture session.</summary>
public enum CameraMirrorState
{
    /// <summary>HUD is hidden and no camera session is active.</summary>
    Idle,

    /// <summary>Live camera preview is active.</summary>
    Running,

    /// <summary>Camera permission is required in Windows Privacy settings.</summary>
    PermissionRequired,

    /// <summary>No camera hardware was detected.</summary>
    NoCamera,

    /// <summary>Camera capture encountered a transient error.</summary>
    Error,
}

/// <summary>Actions exposed in the launcher Actions panel for Camera Mirror.</summary>
public enum CameraMirrorActionKind
{
    /// <summary>Toggle the Camera Mirror HUD window.</summary>
    ToggleHud,

    /// <summary>Flip horizontal mirroring on or off.</summary>
    ToggleMirror,

    /// <summary>Cycle between RoundedRect and Circle preview shapes.</summary>
    CycleShape,

    /// <summary>Toggle the soft ring-light border illumination.</summary>
    ToggleRingLight,
}

/// <summary>Sizing presets for the Camera Mirror HUD.</summary>
public static class CameraMirrorMetrics
{
    /// <summary>Compact preview width in DIPs.</summary>
    public const int CompactWidth = 240;

    /// <summary>Compact preview height in DIPs.</summary>
    public const int CompactHeight = 240;

    /// <summary>Medium preview width in DIPs.</summary>
    public const int MediumWidth = 320;

    /// <summary>Medium preview height in DIPs.</summary>
    public const int MediumHeight = 320;

    /// <summary>Wide preview width in DIPs.</summary>
    public const int WideWidth = 400;

    /// <summary>Wide preview height in DIPs.</summary>
    public const int WideHeight = 260;

    /// <summary>Additional vertical height reserved for HUD controls and padding.</summary>
    public const int ControlsChromeHeight = 84;

    /// <summary>Returns the preview dimensions in DIPs for <paramref name="size"/>.</summary>
    public static (int Width, int Height) PreviewDimensionsFor(CameraMirrorSize size) => size switch
    {
        CameraMirrorSize.Compact => (CompactWidth, CompactHeight),
        CameraMirrorSize.Wide => (WideWidth, WideHeight),
        _ => (MediumWidth, MediumHeight),
    };
}

/// <summary>Platform camera capture lifecycle driver (pure WinRT MediaCapture + MediaFrameReader on Windows).</summary>
public interface ICameraMirrorDriver
{
    /// <summary>Starts the live camera capture session.</summary>
    Task<CameraMirrorPermission> StartSessionAsync(CancellationToken ct = default);

    /// <summary>Immediately stops and disposes the camera capture session so the hardware LED turns off.</summary>
    Task StopSessionAsync();

    /// <summary>Opens Windows Webcam Privacy settings.</summary>
    bool OpenPrivacySettings();
}

/// <summary>Host callback for rendering updates to the Camera Mirror HUD window.</summary>
public interface ICameraMirrorHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for Camera Mirror.</summary>
public static class CameraMirrorAction
{
    /// <summary>Icon key for toggling the Camera Mirror HUD.</summary>
    public const string ToggleIcon = "camera-mirror-toggle";

    /// <summary>Icon key for flipping horizontal mirror mode.</summary>
    public const string FlipIcon = "camera-mirror-flip";

    /// <summary>Icon key for cycling preview shape.</summary>
    public const string ShapeIcon = "camera-mirror-shape";

    /// <summary>Icon key for toggling the ring-light frame.</summary>
    public const string RingLightIcon = "camera-mirror-ring-light";

    /// <summary>Global shortcut to toggle the Camera Mirror HUD (Ctrl+Alt+W, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('W', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for Camera Mirror.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Quick Camera Mirror HUD",
            Footer: "Camera Mirror",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Camera Mirror: Flip Horizontal",
            Footer: "Flip Mirror",
            NamesFrontApp: false,
            Icon: FlipIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Camera Mirror: Circle / Rounded Frame",
            Footer: "Cycle Shape",
            NamesFrontApp: false,
            Icon: ShapeIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Camera Mirror: Toggle Ring Light",
            Footer: "Ring Light",
            NamesFrontApp: false,
            Icon: RingLightIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="CameraMirrorActionKind"/>.</summary>
    public static CameraMirrorActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => CameraMirrorActionKind.ToggleHud,
        FlipIcon => CameraMirrorActionKind.ToggleMirror,
        ShapeIcon => CameraMirrorActionKind.CycleShape,
        RingLightIcon => CameraMirrorActionKind.ToggleRingLight,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Quick Camera Mirror Pre-Meeting HUD.
/// Guarantees camera sessions run strictly while visible, stops immediately on hide/Escape/shutdown,
/// never writes frames to disk, and formats strictly privacy-safe logs (zero camera names or device IDs).
/// </summary>
public sealed class CameraMirrorModel
{
    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether a live camera capture session is currently running.</summary>
    public bool IsSessionRunning { get; private set; }

    /// <summary>Current capture lifecycle state.</summary>
    public CameraMirrorState State { get; private set; } = CameraMirrorState.Idle;

    /// <summary>Whether preview is horizontally mirrored (true by default).</summary>
    public bool IsMirrored { get; private set; } = true;

    /// <summary>Active preview mask shape.</summary>
    public CameraMirrorShape Shape { get; private set; } = CameraMirrorShape.RoundedRect;

    /// <summary>Active preview size preset.</summary>
    public CameraMirrorSize Size { get; private set; } = CameraMirrorSize.Medium;

    /// <summary>Whether the soft ring-light frame is enabled.</summary>
    public bool IsRingLightOn { get; private set; }

    /// <summary>Opens the HUD and starts the live camera session.</summary>
    public async Task OpenAsync(
        ICameraMirrorDriver driver,
        ICameraMirrorHost? host = null,
        CancellationToken ct = default)
    {
        IsVisible = true;
        host?.RenderHud();

        try
        {
            var permission = await driver.StartSessionAsync(ct).ConfigureAwait(false);
            if (!IsVisible || ct.IsCancellationRequested)
            {
                await driver.StopSessionAsync().ConfigureAwait(false);
                IsSessionRunning = false;
                State = CameraMirrorState.Idle;
                return;
            }

            switch (permission)
            {
                case CameraMirrorPermission.Authorized:
                    IsSessionRunning = true;
                    State = CameraMirrorState.Running;
                    break;
                case CameraMirrorPermission.Denied:
                    IsSessionRunning = false;
                    State = CameraMirrorState.PermissionRequired;
                    break;
                case CameraMirrorPermission.Unavailable:
                    IsSessionRunning = false;
                    State = CameraMirrorState.NoCamera;
                    break;
            }
        }
        catch (OperationCanceledException)
        {
            await driver.StopSessionAsync().ConfigureAwait(false);
            IsSessionRunning = false;
            State = CameraMirrorState.Idle;
        }
        catch
        {
            await driver.StopSessionAsync().ConfigureAwait(false);
            IsSessionRunning = false;
            State = CameraMirrorState.Error;
        }
        finally
        {
            host?.RenderHud();
        }
    }

    /// <summary>Hides the HUD and immediately stops and disposes the camera capture session.</summary>
    public async Task CloseAsync(ICameraMirrorDriver driver, ICameraMirrorHost? host = null)
    {
        IsVisible = false;
        IsSessionRunning = false;
        State = CameraMirrorState.Idle;
        try
        {
            await driver.StopSessionAsync().ConfigureAwait(false);
        }
        catch
        {
            // Ignore cleanup errors on stop.
        }
        host?.RenderHud();
    }

    /// <summary>Shuts down the HUD cleanly, guaranteeing <see cref="IsSessionRunning"/> is false.</summary>
    public Task ShutdownAsync(ICameraMirrorDriver driver, ICameraMirrorHost? host = null) =>
        CloseAsync(driver, host);

    /// <summary>Toggles horizontal mirror flip.</summary>
    public void ToggleMirror(ICameraMirrorHost? host = null)
    {
        IsMirrored = !IsMirrored;
        host?.RenderHud();
    }

    /// <summary>Cycles preview shape between <see cref="CameraMirrorShape.RoundedRect"/> and <see cref="CameraMirrorShape.Circle"/>.</summary>
    public void CycleShape(ICameraMirrorHost? host = null)
    {
        Shape = Shape == CameraMirrorShape.RoundedRect
            ? CameraMirrorShape.Circle
            : CameraMirrorShape.RoundedRect;
        host?.RenderHud();
    }

    /// <summary>Cycles preview size preset: Compact -> Medium -> Wide -> Compact.</summary>
    public void CycleSize(ICameraMirrorHost? host = null)
    {
        Size = Size switch
        {
            CameraMirrorSize.Compact => CameraMirrorSize.Medium,
            CameraMirrorSize.Medium => CameraMirrorSize.Wide,
            _ => CameraMirrorSize.Compact,
        };
        host?.RenderHud();
    }

    /// <summary>Toggles the soft ring-light illumination frame.</summary>
    public void ToggleRingLight(ICameraMirrorHost? host = null)
    {
        IsRingLightOn = !IsRingLightOn;
        host?.RenderHud();
    }

    /// <summary>Formats a concise non-PII status summary (zero camera names or device IDs).</summary>
    public string FormatSummary() => State switch
    {
        CameraMirrorState.Running => "Camera Mirror: Active",
        CameraMirrorState.PermissionRequired => "Camera Mirror: Permission Required",
        CameraMirrorState.NoCamera => "Camera Mirror: No Camera",
        CameraMirrorState.Error => "Camera Mirror: Unavailable",
        _ => "Camera Mirror: Off",
    };

    /// <summary>Formats a strictly privacy-safe log line (flags/enums only; never camera names or device IDs).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "camera_mirror shown={0} state={1} mirrored={2} shape={3} size={4} ringLight={5}",
        IsVisible,
        State,
        IsMirrored,
        Shape,
        Size,
        IsRingLightOn);
}
