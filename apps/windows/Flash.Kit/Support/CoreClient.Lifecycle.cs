using Flash.Core;

namespace Flash.Kit.Support;

public sealed partial class CoreClient
{
    private static ICoreClient Detached { get; } = new NoCoreClient();
    private Core.Core? _core;

    /// <summary>Wraps a live <see cref="Core.Core"/>.</summary>
    public CoreClient(Core.Core core)
    {
        ArgumentNullException.ThrowIfNull(core);
        _core = core;
    }

    /// <summary>Detaches from the underlying core so subsequent calls match <see cref="NoCoreClient"/>
    /// instead of throwing <see cref="ObjectDisposedException"/>.</summary>
    public void Detach() => System.Threading.Volatile.Write(ref _core, null);

    private Core.Core? CurrentCore => System.Threading.Volatile.Read(ref _core);

    private Core.Core LiveCore =>
        CurrentCore ?? throw new FlashException(FlashErrorKind.Internal, "the core is not running", "");
}
