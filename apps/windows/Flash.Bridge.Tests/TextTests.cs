using System.Collections.Concurrent;
using Flash.Core;
using FlashCore = Flash.Core.Core;

namespace Flash.Bridge.Tests;

public sealed class TextTests
{
    private sealed class Events : IDisposable
    {
        private readonly BlockingCollection<ResultBlock> _blocks = new();

        public void OnEvent(FlashEvent ev)
        {
            if (ev is ResultsEvent r)
            {
                _blocks.Add(r.Block);
            }
        }

        public ResultBlock WaitFor(ulong queryNo)
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (DateTime.UtcNow < deadline)
            {
                if (_blocks.TryTake(out var block, TimeSpan.FromMilliseconds(50)))
                {
                    if (block.QueryNo == queryNo)
                    {
                        return block;
                    }
                    block.Dispose();
                }
            }
            throw new TimeoutException($"no block for query {queryNo}");
        }

        public void Dispose()
        {
            while (_blocks.TryTake(out var b))
            {
                b.Dispose();
            }
            _blocks.Dispose();
        }
    }

    [Fact]
    public void TextInputNeedsTheFeature()
    {
        using var dir = new Scratch("text-needs-feature");
        using var events = new Events();
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = events.OnEvent });
        var ex = Assert.Throws<FlashException>(() => core.SetTextInput("hello", TextSource.Selection));
        Assert.Equal(FlashErrorKind.InvalidArgument, ex.Kind);
    }

    [Fact]
    public void TextScopeListsTheActions()
    {
        using var dir = new Scratch("text-lists-actions");
        using var events = new Events();
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = events.OnEvent, Features = CoreFeatures.SelectedText });
        core.SetTextInput("hello world", TextSource.Selection);
        using var block = events.WaitFor(core.Search("snake", SearchScope.Text));
        Assert.True(block.Count >= 1);
        var row = block.Record(0);
        Assert.Equal("snake_case", row.Title);
        Assert.Equal("hello_world", row.Subtitle);
        var action = core.Activate(block.QueryNo, block.BlockNo, 0, Pick.Primary);
        Assert.Equal(FlashActionKind.PasteText, action.Kind);
        Assert.Equal("hello_world", action.Argument);
    }

    [Fact]
    public void ClearedInputFindsNothing()
    {
        using var dir = new Scratch("text-cleared-empty");
        using var events = new Events();
        using var core = new FlashCore(new CoreConfig { DataDir = dir.Path, OnEvent = events.OnEvent, Features = CoreFeatures.SelectedText });
        core.SetTextInput("hello", TextSource.Selection);
        core.ClearTextInput();
        using var block = events.WaitFor(core.Search("", SearchScope.Text));
        Assert.Equal(0, block.Count);
    }
}
