using Flash.Core;

namespace Flash.Bridge.Tests;

// The log is process-wide and these tests share the process with every other bridge test, so they
// only pass arguments the core rejects before it looks at the log state.
public sealed class LogTests
{
    [Fact]
    public void LogInitRejectsAnEmptyDirectoryAndAnUnknownLevel()
    {
        var empty = Assert.Throws<FlashException>(() => Log.InitializeRaw("", (uint)LogLevel.Info));
        Assert.Equal(FlashErrorKind.InvalidArgument, empty.Kind);

        var level = Assert.Throws<FlashException>(() => Log.InitializeRaw(Path.GetTempPath(), 99));
        Assert.Equal(FlashErrorKind.InvalidArgument, level.Kind);
    }

    [Fact]
    public void LogWriteRejectsAnUnknownSourceOrLevel()
    {
        var source = Assert.Throws<FlashException>(() => Log.WriteRaw((uint)LogLevel.Info, 99, "x"));
        Assert.Equal(FlashErrorKind.InvalidArgument, source.Kind);

        var level = Assert.Throws<FlashException>(() => Log.WriteRaw(99, 2, "x"));
        Assert.Equal(FlashErrorKind.InvalidArgument, level.Kind);
    }
}
