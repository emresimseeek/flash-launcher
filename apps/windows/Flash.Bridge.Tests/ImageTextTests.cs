using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using Flash.Core;
using Flash.Core.Native;

namespace Flash.Bridge.Tests;

public sealed class ImageTextTests
{
    private static readonly byte[] _pngBytes =
    [
        0x89, (byte)'P', (byte)'N', (byte)'G', (byte)'\r', (byte)'\n', 0x1A, (byte)'\n',
    ];

    [Fact]
    public unsafe void ImageTextConstantsAndLayoutMatchNative()
    {
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_CAPTURE, (ulong)CoreFeatures.Capture);
        Assert.Equal(1UL << 59, (ulong)CoreFeatures.Capture);
        Assert.Equal(NativeMethods.FLASH_CONFIG_FLAG_TEXT_IN_IMAGES, (ulong)CoreFeatures.TextInImages);
        Assert.Equal(1UL << 60, (ulong)CoreFeatures.TextInImages);
        Assert.Equal(14u, (uint)Pick.ImageText);
        Assert.Equal((uint)FlashPick.ImageText, (uint)Pick.ImageText);
        Assert.Equal(51u, NativeMethods.FLASH_PLUGIN_CAPTURE);
        Assert.Equal(1u, (uint)ImageTextPurpose.ScreenArea);
        Assert.Equal(2u, (uint)ImageTextPurpose.Clip);
        Assert.Equal(3u, (uint)ImageTextPurpose.Screenshot);
        Assert.Equal(0u, (uint)ImageTextLevel.Accurate);
        Assert.Equal(1u, (uint)ImageTextLevel.Fast);
        Assert.Equal(1u, (uint)ImageTextStatus.Read);
        Assert.Equal(2u, (uint)ImageTextStatus.NotRead);
        Assert.Equal(21u, (uint)FlashEventKind.ImageTextWanted);
        Assert.Equal(40, sizeof(FlashImageTextRequest));
        Assert.Equal(0, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.struct_size)));
        Assert.Equal(4, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.purpose)));
        Assert.Equal(8, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.request_id)));
        Assert.Equal(16, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.path)));
        Assert.Equal(32, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.level)));
        Assert.Equal(36, (int)Marshal.OffsetOf<FlashImageTextRequest>(nameof(FlashImageTextRequest.reserved)));
    }

    [Fact]
    public void CaptureFeatureBitAndImageTextRoundTrip()
    {
        using var dir = new Scratch("image-text-bridge");
        if (OperatingSystem.IsWindows())
        {
            // The bit only shows the capture rows here; the app captures, so the core runs no capture program.
            using var windowsCore = new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.Capture });
            var notRun = Assert.Throws<FlashException>(() => windowsCore.RunProgram("capture:area"));
            Assert.Equal(FlashErrorKind.NotFound, notRun.Kind);
            return;
        }
        if (!OperatingSystem.IsMacOS())
        {
            var ex = Assert.Throws<FlashException>(() =>
                new Core.Core(new Core.CoreConfig { DataDir = dir.Path, OnEvent = _ => { }, Features = CoreFeatures.Capture }));
            Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
            return;
        }

        var wanted = new ConcurrentQueue<ImageTextWantedEvent>();
        var done = new ConcurrentQueue<ProgramDoneEvent>();
        using var signal = new SemaphoreSlim(0);
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = dir.Path,
            OnEvent = ev =>
            {
                if (ev is ImageTextWantedEvent req)
                {
                    wanted.Enqueue(req);
                    signal.Release();
                }
                else if (ev is ProgramDoneEvent prog)
                {
                    done.Enqueue(prog);
                    signal.Release();
                }
            },
            Features = CoreFeatures.Capture
        });

        TestHooks.SetCaptureFake(core, _pngBytes);
        var runId1 = core.RunProgram("capture:text");
        var req1 = WaitFor(wanted, signal);
        var done1 = WaitFor(done, signal, d => d.RunId == runId1);
        Assert.Equal(ImageTextPurpose.ScreenArea, req1.Purpose);
        Assert.True(req1.RequestId > 0);
        Assert.True(File.Exists(req1.Path));
        Assert.Equal(ProgramOutcome.Exited, done1.Outcome);
        Assert.Equal(0, done1.ExitCode);
        Assert.Equal(NativeMethods.FLASH_PLUGIN_CAPTURE, done1.Plugin);

        var copy = core.ImageTextRecognized(req1.RequestId, ImageTextStatus.Read, "  One \r\n\n Two  ");
        Assert.Equal(Flash.Core.FlashActionKind.CopyText, copy.Kind);
        Assert.Equal("One\nTwo", copy.Argument);
        Assert.False(File.Exists(req1.Path));

        var notFound = Assert.Throws<FlashException>(() =>
            core.ImageTextRecognized(req1.RequestId, ImageTextStatus.Read, "again"));
        Assert.Equal(FlashErrorKind.NotFound, notFound.Kind);

        TestHooks.SetCaptureFake(core, _pngBytes);
        var runId2 = core.RunProgram("capture:text");
        var req2 = WaitFor(wanted, signal);
        _ = WaitFor(done, signal, d => d.RunId == runId2);
        var emptyMsg = core.ImageTextRecognized(req2.RequestId, ImageTextStatus.NotRead, string.Empty);
        Assert.Equal(Flash.Core.FlashActionKind.ShowMessage, emptyMsg.Kind);
        Assert.Equal("No text found in that area.", emptyMsg.Argument);
    }

    private static T WaitFor<T>(ConcurrentQueue<T> queue, SemaphoreSlim signal, Func<T, bool>? filter = null)
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < deadline)
        {
            while (queue.TryDequeue(out var item))
            {
                if (filter is null || filter(item))
                {
                    return item;
                }
            }
            signal.Wait(TimeSpan.FromMilliseconds(50), TestContext.Current.CancellationToken);
        }
        throw new TimeoutException($"Timed out waiting for {typeof(T).Name}");
    }
}
