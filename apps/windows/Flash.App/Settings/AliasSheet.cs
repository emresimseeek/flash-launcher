using Flash.Kit.Settings;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings;

/// <summary>The sheet that edits one item's aliases, shared by every page that lists items with aliases.</summary>
internal static class AliasSheet
{
    /// <summary>Builds the sheet for <paramref name="title"/>'s <paramref name="aliases"/>; the caller opens it.
    /// A removal or a successful add closes it, since the page under it rebuilds with the new list.</summary>
    public static StackPanel Build(SettingsPageHost host, string title, IReadOnlyList<string> aliases, Func<string, bool> add, Action<string> remove)
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text($"Aliases for {title}", "SettingsHeading"));
        foreach (var alias in aliases)
        {
            sheet.Children.Add(Row(alias, Button("Remove", () =>
            {
                host.CloseSheet();
                remove(alias);
            })));
        }
        var field = Field("", "New alias", "flash.settings.alias-field");
        sheet.Children.Add(field);
        sheet.Children.Add(Buttons(
            Button("Add", () =>
            {
                if (add(field.Text))
                {
                    host.CloseSheet();
                }
            }, primary: true),
            Button("Done", host.CloseSheet)));
        return sheet;
    }
}
