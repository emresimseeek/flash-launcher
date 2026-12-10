using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// The split pane's detail: the core sends the metadata pairs before the markdown, and the pane shows the
/// content on top with the pairs below it as a label/value grid.
/// </summary>
public sealed class SplitDetailLayoutTests
{
    private const uint Label = 512;

    private static DocRun Run(ushort block, uint blockNo, string text, uint style = 0, ushort level = 0) =>
        new(block, level, blockNo, style, 0, text, "");

    [Fact]
    public void MetadataPairsLeaveTheContentAndKeepTheirOrder()
    {
        var layout = SplitDetailLayout.From([
            Run(2, 1, "Author", Label),
            Run(2, 1, "Ada"),
            Run(2, 2, "Year", Label),
            Run(2, 2, "1843"),
            Run(4, 3, "Notes", level: 1),
            Run(3, 4, "First "),
            Run(3, 4, "program"),
        ]);

        Assert.Equal([new DetailPair("Author", "Ada"), new DetailPair("Year", "1843")], layout.Metadata);
        Assert.Equal(
            [new DetailParagraph(DetailParagraphKind.Heading, "Notes"), new DetailParagraph(DetailParagraphKind.Body, "First program")],
            layout.Content);
    }

    [Fact]
    public void EachBlockKindMapsToItsOwnParagraphKind()
    {
        var layout = SplitDetailLayout.From([
            Run(1, 1, "Title"),
            Run(4, 2, "Heading"),
            Run(5, 3, "Quoted"),
            Run(7, 4, "let x = 1;"),
            Run(6, 5, "Item"),
        ]);

        Assert.Equal(
            [
                DetailParagraphKind.Heading,
                DetailParagraphKind.Heading,
                DetailParagraphKind.Note,
                DetailParagraphKind.Code,
                DetailParagraphKind.Body,
            ],
            layout.Content.Select(p => p.Kind));
    }

    [Fact]
    public void BlankBlocksAndTrailingSpaceAreDropped()
    {
        var layout = SplitDetailLayout.From([Run(3, 1, "   "), Run(3, 2, "Text  "), Run(8, 3, "")]);

        Assert.Equal([new DetailParagraph(DetailParagraphKind.Body, "Text")], layout.Content);
        Assert.Empty(layout.Metadata);
        Assert.False(layout.IsEmpty);
    }

    [Fact]
    public void APairWithoutAValueKeepsItsLabel()
    {
        var layout = SplitDetailLayout.From([Run(2, 1, "Status", Label)]);

        Assert.Equal([new DetailPair("Status", "")], layout.Metadata);
        Assert.Empty(layout.Content);
        Assert.False(layout.IsEmpty);
    }

    [Fact]
    public void NoRunsIsEmpty()
    {
        Assert.True(SplitDetailLayout.From([]).IsEmpty);
    }
}
