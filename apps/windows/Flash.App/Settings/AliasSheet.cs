using System.Text;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings;

/// <summary>The sheet that edits one item's aliases, shared by every page that lists items with aliases.</summary>
internal static class AliasSheet
{
    private const int MaxAliasBytes = 64;

    /// <summary>Builds the sheet for <paramref name="title"/>'s <paramref name="aliases"/>; the caller opens it.
    /// A removal or a successful add closes it, since the page under it rebuilds with the new list.</summary>
    public static StackPanel Build(
        SettingsPageHost host,
        string title,
        IReadOnlyList<string> aliases,
        Func<string, bool> add,
        Action<string> remove,
        Func<string?>? errorOf = null)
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
        var error = Error(null, "flash.settings.alias-error");

        void ShowError(string? message)
        {
            error.Text = message ?? "";
            error.Visibility = string.IsNullOrEmpty(message) ? Visibility.Collapsed : Visibility.Visible;
        }

        void Submit()
        {
            var trimmed = field.Text.Trim();
            if (trimmed.Length == 0)
            {
                ShowError("Enter an alias.");
                _ = field.Focus(FocusState.Programmatic);
                return;
            }
            if (trimmed.Any(static c => char.IsWhiteSpace(c) || char.IsControl(c)))
            {
                ShowError("Aliases cannot contain spaces.");
                _ = field.Focus(FocusState.Programmatic);
                return;
            }
            if (Encoding.UTF8.GetByteCount(trimmed) > MaxAliasBytes)
            {
                ShowError("Aliases must be 64 characters or fewer.");
                _ = field.Focus(FocusState.Programmatic);
                return;
            }
            if (add(trimmed))
            {
                host.CloseSheet();
                return;
            }
            ShowError(errorOf?.Invoke() ?? SettingErrors.AliasRejectedText);
            _ = field.Focus(FocusState.Programmatic);
        }

        field.TextChanged += (_, _) =>
        {
            if (error.Visibility == Visibility.Visible)
            {
                ShowError(null);
            }
        };
        field.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                Submit();
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                host.CloseSheet();
            }
        };
        // Always focus the input when the sheet opens, even when existing aliases put Remove buttons above it.
        field.Loaded += (_, _) => _ = field.Focus(FocusState.Programmatic);

        sheet.Children.Add(field);
        sheet.Children.Add(error);
        sheet.Children.Add(Buttons(
            Button("Add", Submit, primary: true, automationId: "flash.settings.alias-add"),
            Button("Done", host.CloseSheet, automationId: "flash.settings.alias-done")));
        return sheet;
    }
}
