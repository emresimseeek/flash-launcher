using Flash.Kit.HotKey;

namespace Flash.Kit.Tests;

// The only tests that touch the real RegisterHotKey: one at a time, on a combo nobody uses by default,
// never on Alt+Space.
[CollectionDefinition(nameof(RealHotkeyCollection), DisableParallelization = true)]
public sealed class RealHotkeyCollection;

[Collection(nameof(RealHotkeyCollection))]
public sealed class Win32HotkeyRegistrarTests
{
    private const HotKeyModifiers Rare = HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Shift | HotKeyModifiers.NoRepeat;

    // VK_F11 (winuser.h); the window is null, so the registration belongs to this test's thread.
    private const uint F11 = 0x7A;

    [Fact]
    public void RegistersAndUnregistersARareCombo()
    {
        var registrar = new Win32HotkeyRegistrar(0, 11);
        var first = registrar.Register(Rare, F11);
        Assert.True(first != HotKeyCenter.ErrorHotkeyAlreadyRegistered, "Ctrl+Alt+Shift+F11 is held by another process on this PC");
        Assert.Equal(0, first);
        registrar.Unregister();
        // Released: the same combo registers again.
        Assert.Equal(0, registrar.Register(Rare, F11));
        registrar.Unregister();
    }

    [Fact]
    public void ASecondRegistrationOfTheComboIsTaken()
    {
        var holder = new Win32HotkeyRegistrar(0, 11);
        var second = new Win32HotkeyRegistrar(0, 12);
        var first = holder.Register(Rare, F11);
        Assert.True(first != HotKeyCenter.ErrorHotkeyAlreadyRegistered, "Ctrl+Alt+Shift+F11 is held by another process on this PC");
        try
        {
            Assert.Equal(HotKeyCenter.ErrorHotkeyAlreadyRegistered, second.Register(Rare, F11));
        }
        finally
        {
            second.Unregister();
            holder.Unregister();
        }
    }
}
