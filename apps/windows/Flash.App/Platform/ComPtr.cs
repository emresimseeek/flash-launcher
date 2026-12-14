namespace Flash.App.Platform;

/// <summary>Releases CsWin32 COM structs through their vtable (marshalling is off, so there is no wrapper to dispose).</summary>
internal static unsafe class ComPtr
{
    // IUnknown's third slot.
    private const int ReleaseSlot = 2;

    /// <summary>Releases <paramref name="com"/> when it is set.</summary>
    public static void Release<T>(T* com) where T : unmanaged
    {
        if (com is not null)
        {
            _ = ((delegate* unmanaged[Stdcall]<T*, uint>)(*(void***)com)[ReleaseSlot])(com);
        }
    }
}
