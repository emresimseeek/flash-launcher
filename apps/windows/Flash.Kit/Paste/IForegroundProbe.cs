namespace Flash.Kit.Paste;

/// <summary>What is in front.</summary>
public enum FrontKind
{
    /// <summary>No foreground window.</summary>
    None,
    /// <summary>One of Flash's own windows.</summary>
    Flash,
    /// <summary>The desktop or the taskbar: Ctrl+V there would act on the shell, not an app.</summary>
    Shell,
    /// <summary>An app window.</summary>
    App,
}

/// <summary>The integrity of the app in front, against Flash's own.</summary>
public enum TargetIntegrity
{
    /// <summary>The same or lower: input reaches it.</summary>
    Medium,
    /// <summary>Higher: injected input is dropped without an error.</summary>
    Elevated,
    /// <summary>Its token could not be read; treated as elevated.</summary>
    Unreadable,
}

/// <summary>Reads the foreground window for the paste.</summary>
public interface IForegroundProbe
{
    /// <summary>What is in front now.</summary>
    FrontKind Front();

    /// <summary>The integrity of the process in front.</summary>
    TargetIntegrity Integrity();
}
