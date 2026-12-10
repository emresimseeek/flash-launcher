using System.Runtime.InteropServices;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Owns a native core handle; freeing it joins the core threads (no callback after free).</summary>
internal sealed class CoreHandle : SafeHandle
{
    // The callback context lives exactly as long as the native core: it is freed only after
    // flash_core_free has joined the threads that could still read it. Keeping it here also
    // frees it when the app never disposes its Core and the finalizer releases the handle.
    private GCHandle _listener;
    private GCHandle _hostServices;

    public CoreHandle(nint handle, GCHandle listener, GCHandle hostServices = default) : base(0, ownsHandle: true)
    {
        SetHandle(handle);
        _listener = listener;
        _hostServices = hostServices;
    }

    public override bool IsInvalid => handle == 0;

    protected override unsafe bool ReleaseHandle()
    {
        NativeMethods.flash_core_free((Native.FlashCore*)handle);
        if (_listener.IsAllocated)
        {
            _listener.Free();
        }
        if (_hostServices.IsAllocated)
        {
            _hostServices.Free();
        }
        return true;
    }
}

/// <summary>Keeps the native core alive for the length of one native call.</summary>
/// <remarks>Every call into the core goes through a lease. Without it, a Core whose last use is the
/// native call itself may be collected mid-call, and its handle's finalizer would free the core under
/// that call. Disposing the Core while a lease is open only defers the free until the lease ends.</remarks>
internal readonly unsafe ref struct CoreLease
{
    private readonly CoreHandle _handle;

    /// <exception cref="ObjectDisposedException">The core was already disposed.</exception>
    public CoreLease(CoreHandle handle)
    {
        var added = false;
        handle.DangerousAddRef(ref added);
        _handle = handle;
    }

    public Native.FlashCore* Raw => (Native.FlashCore*)_handle.DangerousGetHandle();

    public void Dispose() => _handle.DangerousRelease();
}
