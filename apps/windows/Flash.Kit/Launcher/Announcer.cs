namespace Flash.Kit.Launcher;

/// <summary>Speaks a short status to a screen reader (a polite notification); the app raises it through
/// UI Automation, the tests record it. Texts never carry a combo, a query or a clip.</summary>
public interface IAnnouncer
{
    /// <summary>Announces <paramref name="text"/>.</summary>
    void Announce(string text);
}

/// <summary>Announces nothing (no window to speak from yet).</summary>
public sealed class SilentAnnouncer : IAnnouncer
{
    /// <inheritdoc />
    public void Announce(string text)
    {
    }
}
