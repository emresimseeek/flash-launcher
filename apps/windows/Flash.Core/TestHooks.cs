using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Wrappers over the flash_test_* exports: unstable, test only.</summary>
internal static unsafe class TestHooks
{
    public static void ForceError(uint kind)
    {
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_test_force_error(kind, &error), error);
    }

    public static void ForcePanic()
    {
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_test_force_panic(&error), error);
    }

    public static ResultBlock DummyResults(Core core)
    {
        FlashResultHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = core.Acquire())
        {
            status = NativeMethods.flash_test_dummy_results(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ResultBlock.Take(block);
    }

    public static void SetClock(Core core, long unixMs)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = core.Acquire())
        {
            status = NativeMethods.flash_test_set_clock(lease.Raw, unixMs, &error);
        }
        FlashException.Check(status, error);
    }

    public static void FireEvent(Core core)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = core.Acquire())
        {
            status = NativeMethods.flash_test_fire_event(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetClipMirrorCap(Core core, uint items)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = core.Acquire())
        {
            status = NativeMethods.flash_test_set_clip_mirror_cap(lease.Raw, items, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetIntegrationHome(Core core, string home)
    {
        ArgumentNullException.ThrowIfNull(home);
        var bytes = System.Text.Encoding.UTF8.GetBytes(home);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            var str = new FlashStr { ptr = ptr, len = (nuint)bytes.Length };
            using var lease = core.Acquire();
            status = NativeMethods.flash_test_set_integration_home(lease.Raw, str, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetShellFake(Core core, byte[] output, int exitCode = 0)
    {
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = output)
        {
            using var lease = core.Acquire();
            status = NativeMethods.flash_test_set_shell_fake(lease.Raw, ptr, (nuint)output.Length, exitCode, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetPackagesFake(Core core, byte[] payload)
    {
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = payload)
        {
            using var lease = core.Acquire();
            status = NativeMethods.flash_test_set_packages_fake(lease.Raw, ptr, (nuint)payload.Length, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetSpeedTestFake(Core core, byte[] output, int exitCode = 0)
    {
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = output)
        {
            using var lease = core.Acquire();
            status = NativeMethods.flash_test_set_speed_test_fake(lease.Raw, ptr, (nuint)output.Length, exitCode, &error);
        }
        FlashException.Check(status, error);
    }

    public static void SetCaptureFake(Core core, byte[] png)
    {
        ArgumentNullException.ThrowIfNull(core);
        ArgumentNullException.ThrowIfNull(png);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = png)
        {
            using var lease = core.Acquire();
            status = NativeMethods.flash_test_set_capture_fake(
                lease.Raw,
                png.Length == 0 ? null : ptr,
                (nuint)png.Length,
                &error);
        }
        FlashException.Check(status, error);
    }
}
