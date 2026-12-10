using Flash.Core;
using Flash.Kit.App;

namespace Flash.Kit.Tests;

public sealed class PluginHostCallHandlerTests
{
    [Fact]
    public void RecordModeRepliesDeterministicallyToAllOps()
    {
        var replies = new List<(ulong Id, PluginHostReplyStatus Status, string Payload)>();
        var lines = new List<string>();
        var handler = new PluginHostCallHandler(
            (id, status, payload) => replies.Add((id, status, payload)),
            recordMode: true,
            line => lines.Add(line));

        var ops = Enum.GetValues<PluginHostOp>();
        for (var i = 0; i < ops.Length; i++)
        {
            handler.Handle(new PluginHostCallEvent((ulong)(i + 1), ops[i], "test/p", "{}"));
        }

        Assert.Equal(ops.Length, replies.Count);
        Assert.Equal(ops.Length, lines.Count);
        Assert.All(replies, r => Assert.Equal(PluginHostReplyStatus.Ok, r.Status));
        Assert.Contains("notepad.exe", replies[0].Payload, StringComparison.Ordinal);
    }

    [Fact]
    public async Task LiveWindowsListUsesPlatformAdapter()
    {
        var tcs = new TaskCompletionSource<(ulong Id, PluginHostReplyStatus Status, string Payload)>();
        var handler = new PluginHostCallHandler(
            (id, status, payload) => tcs.TrySetResult((id, status, payload)),
            recordMode: false,
            platform: new PluginHostCallPlatform
            {
                ListWindows = () => [new PluginWindowSnapshot("0x10", "Notes", "Notepad", "notepad.exe", 99, true, false)],
            });

        handler.Handle(new PluginHostCallEvent(42, PluginHostOp.WindowsList, "test/p", "{}"));
        var reply = await tcs.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.Equal(42UL, reply.Id);
        Assert.Equal(PluginHostReplyStatus.Ok, reply.Status);
        Assert.Contains("\"id\":\"0x10\"", reply.Payload, StringComparison.Ordinal);
        Assert.Contains("\"title\":\"Notes\"", reply.Payload, StringComparison.Ordinal);
    }

    [Fact]
    public void CurrentEnvPopulatesAllFields()
    {
        var env = PluginHostCallHandler.CurrentEnv(isDark: false);
        Assert.Equal("light", env.Theme);
        Assert.False(string.IsNullOrWhiteSpace(env.Locale));
        Assert.False(string.IsNullOrWhiteSpace(env.Timezone));
        Assert.True(env.HourCycle is "12h" or "24h");
    }
}
