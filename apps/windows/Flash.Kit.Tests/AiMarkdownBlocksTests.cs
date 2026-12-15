using Flash.Kit.AI;

namespace Flash.Kit.Tests;

/// <summary>The AI answer's blocks: every kind the replies draw, the streaming-safe open fence, and the source
/// slices that let a streaming view keep every block but the last.</summary>
public sealed class AiMarkdownBlocksTests
{
    [Fact]
    public void HeadingsKeepTheirLevelAndDropTheMarkers()
    {
        var blocks = AiMarkdownBlocks.Parse("# One\n### Three ###\n###### Six\n####### Seven");
        Assert.Equal([1, 3, 6], blocks.Take(3).Select(b => b.Level));
        Assert.Equal(["One", "Three", "Six"], blocks.Take(3).Select(b => b.Text));
        Assert.Equal(AiBlockKind.Paragraph, blocks[3].Kind);
    }

    [Fact]
    public void AHashWithoutASpaceIsNotAHeading()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("#hashtag"));
        Assert.Equal(AiBlockKind.Paragraph, block.Kind);
    }

    [Fact]
    public void AParagraphKeepsItsLineBreaksAndEndsAtABlankLine()
    {
        var blocks = AiMarkdownBlocks.Parse("first line\nsecond line\n\nnext");
        Assert.Equal(2, blocks.Count);
        Assert.Equal("first line\nsecond line", blocks[0].Text);
        Assert.Equal("next", blocks[1].Text);
    }

    [Fact]
    public void AClosedFenceIsCodeWithItsLanguage()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("```csharp\nvar x = 1;\n\nreturn x;\n```"));
        Assert.Equal(AiBlockKind.Code, block.Kind);
        Assert.Equal("csharp", block.Language);
        Assert.Equal("var x = 1;\n\nreturn x;", block.Text);
        Assert.True(block.IsClosed);
    }

    [Fact]
    public void AnOpenFenceWhileStreamingTakesTheRestAsCode()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("```py\nprint('a')\n# not a heading"));
        Assert.Equal(AiBlockKind.Code, block.Kind);
        Assert.False(block.IsClosed);
        Assert.Equal("print('a')\n# not a heading", block.Text);
    }

    [Fact]
    public void ATildeFenceClosesOnlyOnTildes()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("~~~\n```\ninside\n~~~"));
        Assert.Equal("```\ninside", block.Text);
        Assert.True(block.IsClosed);
    }

    [Fact]
    public void ATableReadsItsHeaderRowsAndAlignment()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("| Name | Count | Note |\n|:---|---:|:-:|\n| a | 1 | x |\n| b \\| c | 2 |"));
        Assert.Equal(AiBlockKind.Table, block.Kind);
        Assert.Equal(3, block.Rows.Count);
        Assert.Equal(["Name", "Count", "Note"], block.Rows[0]);
        Assert.Equal(["a", "1", "x"], block.Rows[1]);
        // A short row is padded and an escaped pipe stays in its cell.
        Assert.Equal(["b | c", "2", ""], block.Rows[2]);
        Assert.Equal([AiTableAlign.Left, AiTableAlign.Right, AiTableAlign.Center], block.Aligns);
    }

    [Fact]
    public void AHeaderWithoutItsDelimiterYetIsAParagraph()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("| Name | Count |"));
        Assert.Equal(AiBlockKind.Paragraph, block.Kind);
    }

    [Fact]
    public void ATableEndsAtABlankLineOrALineWithoutAPipe()
    {
        var blocks = AiMarkdownBlocks.Parse("a | b\n--|--\n1 | 2\nafter");
        Assert.Equal([AiBlockKind.Table, AiBlockKind.Paragraph], blocks.Select(b => b.Kind));
        Assert.Equal(2, blocks[0].Rows.Count);
    }

    [Fact]
    public void BulletsNestByIndent()
    {
        var blocks = AiMarkdownBlocks.Parse("- top\n  - nested\n    * deeper\n+ plus");
        Assert.All(blocks, b => Assert.Equal(AiBlockKind.Bullet, b.Kind));
        Assert.Equal([0, 1, 2, 0], blocks.Select(b => b.Level));
        Assert.Equal(["top", "nested", "deeper", "plus"], blocks.Select(b => b.Text));
    }

    [Fact]
    public void OrderedItemsKeepTheirNumbers()
    {
        var blocks = AiMarkdownBlocks.Parse("1. one\n2) two\n10. ten");
        Assert.All(blocks, b => Assert.Equal(AiBlockKind.Ordered, b.Kind));
        Assert.Equal(["1", "2", "10"], blocks.Select(b => b.Marker));
        Assert.Equal(["one", "two", "ten"], blocks.Select(b => b.Text));
    }

    [Fact]
    public void TaskItemsSayWhetherTheyAreTicked()
    {
        var blocks = AiMarkdownBlocks.Parse("- [ ] open\n- [x] done\n* [X] also done\n- [y] not a task");
        Assert.Equal([AiBlockKind.Task, AiBlockKind.Task, AiBlockKind.Task, AiBlockKind.Bullet], blocks.Select(b => b.Kind));
        Assert.Equal([false, true, true], blocks.Take(3).Select(b => b.Checked));
        Assert.Equal("done", blocks[1].Text);
    }

    [Fact]
    public void AWrappedItemTakesItsIndentedContinuation()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("- a long item\n  that wraps"));
        Assert.Equal("a long item that wraps", block.Text);
    }

    [Fact]
    public void QuotesJoinTheirLines()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("> first\n>second"));
        Assert.Equal(AiBlockKind.Quote, block.Kind);
        Assert.Equal("first\nsecond", block.Text);
    }

    [Theory]
    [InlineData("---")]
    [InlineData("***")]
    [InlineData("___")]
    [InlineData(" - - -")]
    public void RulesAreRules(string line) => Assert.Equal(AiBlockKind.Rule, Assert.Single(AiMarkdownBlocks.Parse(line)).Kind);

    [Fact]
    public void ARuleIsNotABulletAndTwoDashesAreText()
    {
        var blocks = AiMarkdownBlocks.Parse("- - -\n\n--");
        Assert.Equal([AiBlockKind.Rule, AiBlockKind.Paragraph], blocks.Select(b => b.Kind));
    }

    [Fact]
    public void AnInlineCodeSpanDoesNotOpenAFence()
    {
        var block = Assert.Single(AiMarkdownBlocks.Parse("```inline``` and more"));
        Assert.Equal(AiBlockKind.Paragraph, block.Kind);
    }

    [Fact]
    public void CarriageReturnsAreReadAsLineFeeds()
    {
        var blocks = AiMarkdownBlocks.Parse("# Title\r\nbody\r\n");
        Assert.Equal([AiBlockKind.Heading, AiBlockKind.Paragraph], blocks.Select(b => b.Kind));
    }

    [Fact]
    public void EmptyAndNullTextGiveNoBlocks()
    {
        Assert.Empty(AiMarkdownBlocks.Parse(""));
        Assert.Empty(AiMarkdownBlocks.Parse("\n \n"));
        Assert.Empty(AiMarkdownBlocks.Parse(null!));
    }

    [Fact]
    public void WhileAnAnswerGrowsOnlyTheLastBlockChanges()
    {
        const string Full = "# Plan\n\nSome words here.\n\n- one\n- two\n\n```js\nlet a = 1;\nlet b = 2;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |";
        var previous = AiMarkdownBlocks.Parse("");
        for (var length = 1; length <= Full.Length; length++)
        {
            var now = AiMarkdownBlocks.Parse(Full[..length]);
            // Every block before the previous last one is drawn exactly as before.
            for (var b = 0; b < previous.Count - 1; b++)
            {
                Assert.True(now[b].DrawsLike(previous[b]), $"block {b} changed at length {length}");
            }
            previous = now;
        }
        Assert.Equal(
            [AiBlockKind.Heading, AiBlockKind.Paragraph, AiBlockKind.Bullet, AiBlockKind.Bullet, AiBlockKind.Code, AiBlockKind.Table],
            previous.Select(b => b.Kind));
    }

    [Fact]
    public void CellsSplitOnUnescapedPipes()
    {
        Assert.Equal(["a", "b"], AiMarkdownBlocks.Cells("| a | b |"));
        Assert.Equal(["a", "b"], AiMarkdownBlocks.Cells("a|b"));
        Assert.Equal(["x|y"], AiMarkdownBlocks.Cells("| x\\|y |"));
    }
}
