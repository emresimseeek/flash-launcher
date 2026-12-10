namespace Flash.Kit.Keys;

/// <summary>
/// Asks whether the focused element in front is a password field. The answer must come back on the
/// thread that asked (the app posts it there): true, or null for a failure, means "do not expand".
/// </summary>
public interface IPasswordFieldProbe
{
    /// <summary>Asks once; <paramref name="answer"/> runs at most once, on the asking thread.</summary>
    void Ask(Action<bool?> answer);
}
