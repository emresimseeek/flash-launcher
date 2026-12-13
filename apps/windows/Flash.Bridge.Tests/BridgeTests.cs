using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Core;
using FlashEventKind = Flash.Core.Native.FlashEventKind;
using FlashQueryRecord = Flash.Core.Native.FlashQueryRecord;
using FlashRecordKind = Flash.Core.Native.FlashRecordKind;
using FlashResultHeader = Flash.Core.Native.FlashResultHeader;
using FlashResultRecord = Flash.Core.Native.FlashResultRecord;
using FlashShortcutsDangling = Flash.Core.Native.FlashShortcutsDangling;
using NativeMethods = Flash.Core.Native.NativeMethods;

namespace Flash.Bridge.Tests;

public sealed class BridgeTests
{
    // Under bin/, which git ignores, so test runs never write outside the repo.
    private static string TempDir(string name) =>
        Scratch.HeldDirectory(name);

    // Flash_version is the ABI version; the crate version moved to BuildVersion.
    [Fact]
    public void VersionsAreTheAbiAndTheBuild()
    {
        Assert.Equal(1u, FlashCore.AbiVersion());
        Assert.Equal(NativeMethods.FLASH_ABI_VERSION, FlashCore.AbiVersion());
        Assert.Equal("0.3.0", FlashCore.BuildVersion());
    }

    // The new numbers and the event payload size, as the header has them.
    [Fact]
    public unsafe void NewKindsAndTheDanglingPayloadSize()
    {
        Assert.Equal(9u, (uint)FlashActionKind.PasteCalcResult);
        Assert.Equal(10u, (uint)FlashActionKind.RevealFile);
        Assert.Equal(6u, (uint)FlashEventKind.ShortcutsDanglingChanged);
        Assert.Equal(16, sizeof(FlashShortcutsDangling));
        Assert.Equal((int)NativeMethods.FLASH_SHORTCUTS_DANGLING_V1_SIZE, sizeof(FlashShortcutsDangling));
    }

    /// <summary>
    /// A kind no build sends yet is dropped without reading or freeing its payload, whose
    /// owner the wrapper cannot know. Freeing these stack bytes would crash the test host, and the bytes must come
    /// back unchanged. A wrongly delivered event is not visible here (the context is NULL and the callback swallows
    /// exceptions); the Swift test covers delivery.
    /// </summary>
    [Fact]
    public unsafe void AnUnknownEventKindIsNeitherReadNorFreed()
    {
        delegate* unmanaged[Cdecl]<void*, uint, void*, void> callback = &global::Flash.Core.Core.OnNativeEvent;
        var payload = stackalloc byte[64];
        new Span<byte>(payload, 64).Fill(0x5A);
        callback(null, 99, payload);
        Assert.True(new Span<byte>(payload, 64).IndexOfAnyExcept((byte)0x5A) < 0);
    }

    [Fact]
    public void ForcedErrorCarriesItsKind()
    {
        var io = Assert.Throws<FlashException>(() => TestHooks.ForceError(6));
        Assert.Equal(FlashErrorKind.Io, io.Kind);
        Assert.Equal("forced error", io.Message);

        var invalid = Assert.Throws<FlashException>(() => TestHooks.ForceError(0));
        Assert.Equal(FlashErrorKind.InvalidArgument, invalid.Kind);
    }

    [Fact]
    public void ForcedPanicIsInternalAndSurvivable()
    {
        var error = Assert.Throws<FlashException>(TestHooks.ForcePanic);
        Assert.Equal(FlashErrorKind.Internal, error.Kind);
        Assert.Contains("forced panic", error.Details, StringComparison.Ordinal);
        Assert.Equal("0.3.0", FlashCore.BuildVersion());
    }

    [Fact]
    public void DummyBlockReadsInPlace()
    {
        Assert.Equal(32, Unsafe.SizeOf<FlashResultHeader>());
        Assert.Equal(52, Unsafe.SizeOf<FlashResultRecord>());
        Assert.Equal(8, Unsafe.SizeOf<FlashQueryRecord>());
        Assert.Equal(8u, NativeMethods.FLASH_ROW_ACTION_FLAG_TERTIARY);
        Assert.Equal((ulong)CoreFeatures.TertiaryKey, NativeMethods.FLASH_CONFIG_FLAG_TERTIARY_KEY);

        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("dummy"), OnEvent = _ => { } });
        using var block = TestHooks.DummyResults(core);
        AssertDummy(block);
    }

    [Fact]
    public async Task EventsArriveFromACoreThread()
    {
        var testThread = Environment.CurrentManagedThreadId;
        var received = new TaskCompletionSource<(int Thread, FlashEvent Event)>(TaskCreationOptions.RunContinuationsAsynchronously);
        // The index's start-up progress event may come first; this test watches
        // the fired result block.
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = TempDir("events"),
            OnEvent = e =>
        {
            if (e is ResultsEvent)
            {
                received.TrySetResult((Environment.CurrentManagedThreadId, e));
            }
        }
        });
        TestHooks.FireEvent(core);

        var (thread, flashEvent) = await received.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.NotEqual(testThread, thread);
        var results = Assert.IsType<ResultsEvent>(flashEvent);
        using var block = results.Block;
        AssertDummy(block);
    }

    [Fact]
    public async Task AThrowingHandlerStillFreesTheBlock()
    {
        var received = new TaskCompletionSource<ResultBlock>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = TempDir("throwing"),
            OnEvent = e =>
        {
            if (e is not ResultsEvent)
            {
                return;
            }
            received.TrySetResult(((ResultsEvent)e).Block);
            throw new InvalidOperationException("handler bug on purpose");
        }
        });
        TestHooks.FireEvent(core);

        var block = await received.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (!block.IsDisposed && DateTime.UtcNow < deadline)
        {
            await Task.Delay(10, TestContext.Current.CancellationToken);
        }
        Assert.True(block.IsDisposed);
        Assert.Throws<ObjectDisposedException>(() => block.Record(0));
    }

    // Stands in for the WinUI DispatcherQueue context: posts queue up until the "UI thread" runs them.
    private sealed class QueueContext : SynchronizationContext
    {
        public ConcurrentQueue<(SendOrPostCallback Callback, object? State)> Posted { get; } = new();

        public override void Post(SendOrPostCallback d, object? state) => Posted.Enqueue((d, state));

        public async Task<(SendOrPostCallback Callback, object? State)> NextAsync()
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            (SendOrPostCallback, object?) item;
            while (!Posted.TryDequeue(out item))
            {
                Assert.True(DateTime.UtcNow < deadline, "nothing was posted to the context");
                await Task.Delay(10, TestContext.Current.CancellationToken);
            }
            return item;
        }
    }

    [Fact]
    public async Task EventsArePostedThroughTheContext()
    {
        var context = new QueueContext();
        ResultBlock? received = null;
        var handlerThread = 0;
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = TempDir("context"),
            OnEvent = e =>
        {
            if (e is not ResultsEvent)
            {
                return;
            }
            handlerThread = Environment.CurrentManagedThreadId;
            received = ((ResultsEvent)e).Block;
        },
            Context = context
        });
        TestHooks.FireEvent(core);

        // Posts run in order; the index's start-up progress event may be one of them.
        while (received is null)
        {
            var (callback, state) = await context.NextAsync();
            callback(state);
        }
        Assert.Equal(Environment.CurrentManagedThreadId, handlerThread);
        using var block = Assert.IsType<ResultBlock>(received);
        AssertDummy(block);
    }

    [Fact]
    public async Task AThrowingHandlerOnTheContextStillFreesTheBlock()
    {
        var context = new QueueContext();
        ResultBlock? received = null;
        using var core = new Core.Core(new Core.CoreConfig
        {
            DataDir = TempDir("context-throwing"),
            OnEvent = e =>
        {
            if (e is not ResultsEvent)
            {
                return;
            }
            received = ((ResultsEvent)e).Block;
            throw new InvalidOperationException("handler bug on purpose");
        },
            Context = context
        });
        TestHooks.FireEvent(core);

        // The app still sees its own exception on its UI thread; earlier posts (the index's start-up
        // progress event) run without one.
        var threw = false;
        while (!threw)
        {
            var (callback, state) = await context.NextAsync();
            threw = Record.Exception(() => callback(state)) is InvalidOperationException;
        }
        var block = Assert.IsType<ResultBlock>(received);
        Assert.True(block.IsDisposed);
    }

    [Fact]
    public void BlocksNobodyDisposesAreFreedByTheFinalizer()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("finalizer"), OnEvent = _ => { } });
        var abandoned = AbandonBlocks(core);
        GC.Collect();
        GC.WaitForPendingFinalizers();
        Assert.All(abandoned, weak => Assert.False(weak.TryGetTarget(out _)));

        // A disposed block must not be freed a second time by its finalizer.
        DisposeBlocks(core);
        GC.Collect();
        GC.WaitForPendingFinalizers();
        Assert.Equal("0.3.0", FlashCore.BuildVersion());
    }

    [Fact]
    public void MigratorCommandJsonRoundTripsFormatsAndPreview()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("migrator"), OnEvent = _ => { } });
        var formatsJson = core.MigratorCommandJson("{\"op\":\"formats\"}");
        Assert.Contains("\"launcher_archive\"", formatsJson, StringComparison.Ordinal);
        Assert.Contains("\"window_layouts\"", formatsJson, StringComparison.Ordinal);
        var previewJson = core.MigratorCommandJson(
            "{\"op\":\"preview\",\"content\":\"{\\\"snippets\\\":[{\\\"name\\\":\\\"Sig\\\",\\\"keyword\\\":\\\";sig\\\",\\\"text\\\":\\\"Hi\\\"}]}\"}"
        );
        Assert.Contains("\"detected_format\":\"launcher_archive\"", previewJson, StringComparison.Ordinal);
        Assert.Contains("\"snippets\":1", previewJson, StringComparison.Ordinal);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference<ResultBlock>[] AbandonBlocks(Core.Core core) =>
        [.. Enumerable.Range(0, 16).Select(_ => new WeakReference<ResultBlock>(TestHooks.DummyResults(core)))];

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void DisposeBlocks(Core.Core core)
    {
        for (var i = 0; i < 16; i++)
        {
            TestHooks.DummyResults(core).Dispose();
        }
    }

    [Fact]
    public void ADisposedCoreRefusesCalls()
    {
        var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("disposed"), OnEvent = _ => { } });
        core.Dispose();
        Assert.Throws<ObjectDisposedException>(() => TestHooks.FireEvent(core));
        Assert.Throws<ObjectDisposedException>(() => TestHooks.DummyResults(core));
        core.Dispose();
    }

    [Fact]
    public unsafe void BoundsAreCheckedOnEveryRead()
    {
        using var core = new Core.Core(new Core.CoreConfig { DataDir = TempDir("bounds"), OnEvent = _ => { } });
        using var native = TestHooks.DummyResults(core);
        var bytes = native.BytesForTesting();
        var textOffset = BitConverter.ToInt32(bytes, 16);
        var file = MemoryMarshal.Read<FlashResultRecord>(bytes.AsSpan(32 + (52 * 2)));

        // Cut the block inside the last row's title: the title read itself must fail.
        var titleCut = textOffset + (int)file.title.offset + 1;
        using (var view = ViewWithTotal(bytes, titleCut, out var memory))
        {
            try
            {
                var error = Assert.Throws<FlashException>(() => view.Record(2));
                Assert.Equal(FlashErrorKind.Internal, error.Kind);
                Assert.Contains($"text {textOffset + file.title.offset}..", error.Details, StringComparison.Ordinal);
                Assert.Equal("Safari", view.Record(0).Title);
            }
            finally
            {
                NativeMemory.AlignedFree(memory);
            }
        }

        // One byte short only cuts the last row's match ranges, which must fail as well.
        using (var view = ViewWithTotal(bytes, bytes.Length - 1, out var memory))
        {
            try
            {
                var error = Assert.Throws<FlashException>(() => view.Record(2));
                Assert.Contains($"text {textOffset + file.matches.offset}..", error.Details, StringComparison.Ordinal);
            }
            finally
            {
                NativeMemory.AlignedFree(memory);
            }
        }

        // A header that claims more bytes than there are is refused up front.
        var tooLong = NativeMemory.AlignedAlloc((nuint)bytes.Length, 8);
        try
        {
            var copy = new Span<byte>(tooLong, bytes.Length);
            bytes.CopyTo(copy);
            BitConverter.TryWriteBytes(copy[20..], bytes.Length + 1);
            var address = (nint)tooLong;
            var header = Assert.Throws<FlashException>(() => ResultBlock.View((byte*)address, bytes.Length));
            Assert.Equal(FlashErrorKind.Internal, header.Kind);
        }
        finally
        {
            NativeMemory.AlignedFree(tooLong);
        }
    }

    // An 8-byte aligned copy, so the view reads it the way it reads a native block.
    private static unsafe ResultBlock ViewWithTotal(byte[] bytes, int total, out void* memory)
    {
        memory = NativeMemory.AlignedAlloc((nuint)bytes.Length, 8);
        var copy = new Span<byte>(memory, bytes.Length);
        bytes.CopyTo(copy);
        BitConverter.TryWriteBytes(copy[20..], total);
        return ResultBlock.View((byte*)memory, bytes.Length);
    }

    private static void AssertDummy(ResultBlock block)
    {
        Assert.Equal(2u, block.LayoutVersion);
        Assert.Equal(0ul, block.BlockNo);
        Assert.Equal(3, block.Count);
        Assert.Equal(42ul, block.QueryNo);

        var safari = block.Record(0);
        Assert.Equal(0u, safari.Slot);
        Assert.Equal(NativeMethods.FLASH_PLUGIN_APPS, safari.Plugin);
        Assert.Equal((ushort)FlashRecordKind.App, safari.Kind);
        Assert.Equal(1.0f, safari.Score);
        Assert.Equal("Safari", safari.Title);
        Assert.Equal("/Applications/Safari.app", safari.Subtitle);
        Assert.Equal("apps:com.apple.Safari", safari.IconKey);
        Assert.Equal("Application", safari.Accessory);
        Assert.Equal([(0, 1)], safari.Matches);

        var slack = block.Record(1);
        Assert.Equal(1u, slack.Slot);
        Assert.Equal(0.5f, slack.Score);
        Assert.Equal("Slack", slack.Title);
        Assert.Equal("/Applications/Slack.app", slack.Subtitle);
        Assert.Equal("apps:com.tinyspeck.slackmacgap", slack.IconKey);
        Assert.Equal("Application", slack.Accessory);
        Assert.Equal([(0, 1), (2, 1)], slack.Matches);

        var file = block.Record(2);
        Assert.Equal(2u, file.Slot);
        Assert.Equal(NativeMethods.FLASH_PLUGIN_FILES, file.Plugin);
        Assert.Equal((ushort)FlashRecordKind.File, file.Kind);
        Assert.Equal(0.25f, file.Score);
        Assert.Equal("Şeker notları.txt", file.Title);
        Assert.Equal("~/Documents", file.Subtitle);
        Assert.Equal("", file.IconKey);
        Assert.Equal("", file.Accessory);
        Assert.Equal([(0, 2)], file.Matches);

        Assert.Throws<FlashException>(() => block.Record(3));
    }
}
