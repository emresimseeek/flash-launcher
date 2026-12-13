using Flash.Design;
using Flash.Kit.Migrator;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → Advanced section for the 30-Second Full Migrator: import text snippets, quicklinks,
/// aliases, hotkeys, and saved window layouts with dry-run conflict preview and atomic apply.
/// </summary>
internal static class MigratorSection
{
    /// <summary>Builds the 30-Second Full Migrator card for Settings → Advanced.</summary>
    public static UIElement ImportCard(
        MigratorPageModel model,
        Func<Task<string?>>? pickFile)
    {
        var pathField = Field(
            model.FilePath,
            "Archive path (.json, .zip, .gz, .csv, .flashbackup)",
            "flash.settings.migrator.path");

        var passBox = SecretField(
            "Optional passphrase for encrypted archives",
            "flash.settings.migrator.passphrase");
        passBox.Password = model.Passphrase;
        passBox.PasswordChanged += (_, _) => model.SetPassphrase(passBox.Password);

        void SyncPendingInputs()
        {
            var typedPath = pathField.Text.Trim();
            if (!string.Equals(typedPath, model.FilePath, StringComparison.Ordinal))
            {
                model.SetFilePath(typedPath);
            }
            model.SetPassphrase(passBox.Password);
        }

        var pathControls = new List<UIElement> { pathField };
        if (pickFile is not null)
        {
            pathControls.Add(Button("Browse…", async () =>
            {
                if (await pickFile() is { Length: > 0 } picked)
                {
                    model.SetFilePath(picked);
                    model.SetPassphrase(passBox.Password);
                    _ = model.RunPreview();
                }
            }, automationId: "flash.settings.migrator.browse"));
        }

        var rows = new List<UIElement>
        {
            Row("Source archive",
                Buttons(pathControls.ToArray()),
                Note("Supports external launcher JSON/ZIP/gzip archives, snippet bundles, CSV tables, and .flashbackup exports (up to 16 MiB).")),
        };

        var formats = model.Formats;
        if (formats.Count > 0)
        {
            var formatBox = new ComboBox { MinWidth = FlashTokens.Settings.ControlMinWidth };
            AutomationProperties.SetAutomationId(formatBox, "flash.settings.migrator.format");
            AutomationProperties.SetName(formatBox, "Archive format");
            foreach (var fmt in formats)
            {
                formatBox.Items.Add(fmt.Label);
            }
            var selectedIdx = formats.ToList().FindIndex(f => string.Equals(f.Id, model.SelectedFormat, StringComparison.Ordinal));
            formatBox.SelectedIndex = selectedIdx >= 0 ? selectedIdx : 0;
            formatBox.SelectionChanged += (_, _) =>
            {
                if (formatBox.SelectedIndex >= 0 && formatBox.SelectedIndex < formats.Count)
                {
                    var pickedId = formats[formatBox.SelectedIndex].Id;
                    if (!string.Equals(pickedId, model.SelectedFormat, StringComparison.Ordinal))
                    {
                        _ = model.SetFormat(pickedId);
                    }
                }
            };
            rows.Add(Row("Format", formatBox));
        }

        rows.Add(Row("Archive passphrase",
            passBox,
            model.NeedsPassphrase
                ? Warning("This archive is encrypted. Enter its passphrase and click Preview Import.")
                : Note("Passphrases stay in memory only for this import and are never saved or logged.")));

        rows.Add(Row("When an item already exists",
            Choices(
                "migratorConflictPolicy",
                MigratorValues.ConflictPolicyChoices,
                model.ConflictPolicy,
                policy => _ = model.SetConflictPolicy(policy),
                "flash.settings.migrator.policy")));

        rows.Add(Row("Include snippets", Switch(model.IncludeSnippets, "Include snippets", model.SetIncludeSnippets, "flash.settings.migrator.include.snippets")));
        rows.Add(Row("Include quicklinks", Switch(model.IncludeQuicklinks, "Include quicklinks", model.SetIncludeQuicklinks, "flash.settings.migrator.include.quicklinks")));
        rows.Add(Row("Include aliases", Switch(model.IncludeAliases, "Include aliases", model.SetIncludeAliases, "flash.settings.migrator.include.aliases")));
        rows.Add(Row("Include hotkeys", Switch(model.IncludeHotkeys, "Include hotkeys", model.SetIncludeHotkeys, "flash.settings.migrator.include.hotkeys")));
        rows.Add(Row("Include window layouts", Switch(model.IncludeWindowLayouts, "Include window layouts", model.SetIncludeWindowLayouts, "flash.settings.migrator.include.layouts")));

        var applyButton = Button("Apply Migration", () =>
        {
            SyncPendingInputs();
            if (model.RunApply() is { Ok: true })
            {
                passBox.Password = "";
            }
        }, primary: model.CanApply, automationId: "flash.settings.migrator.apply");
        applyButton.IsEnabled = model.CanApply;

        var statusUnder = model.ErrorOf(MigratorPageModel.ErrorKey) is { } err
            ? Error(err, "flash.settings.migrator.error")
            : model.NeedsPassphrase
                ? Warning(model.StatusLine ?? "Enter passphrase to decrypt and preview.")
                : Note(model.StatusLine ?? "Preview inspects your archive safely without modifying Flash data. Overwrites create an automatic safety backup.");

        rows.Add(Row("Migrate",
            Buttons(
                Button("Preview Import", () =>
                {
                    SyncPendingInputs();
                    _ = model.RunPreview();
                }, primary: model.Preview is null, automationId: "flash.settings.migrator.preview"),
                applyButton,
                Button("Reset", model.Reset, automationId: "flash.settings.migrator.reset")),
            statusUnder));

        if (model.Preview is { } preview)
        {
            rows.Add(Row(
                $"Preview · {preview.DetectedLabel}",
                Note(MigratorValues.FormatActionableSummary(preview.ActionableCounts)),
                Note($"Found: {MigratorValues.FormatCountsSummary(preview.Counts)}")));

            if (preview.Conflicts.Count > 0)
            {
                var shown = preview.Conflicts.Take(8).ToList();
                var suffix = preview.Conflicts.Count > shown.Count
                    ? $" (showing first {shown.Count} of {preview.Conflicts.Count})"
                    : "";
                rows.Add(Row($"Conflicts ({preview.Conflicts.Count}){suffix}", Note($"Policy: {MigratorValues.ResolutionLabel(preview.ConflictPolicy)}")));
                foreach (var conflict in shown)
                {
                    rows.Add(Row(
                        $"{MigratorValues.KindLabel(conflict.Kind)} · {conflict.Key}",
                        Note(MigratorValues.ResolutionLabel(conflict.Resolution)),
                        Note($"Existing: {conflict.Existing} → Incoming: {conflict.Incoming}")));
                }
            }

            if (preview.Warnings.Count > 0)
            {
                rows.Add(Row(
                    $"Warnings ({preview.Warnings.Count})",
                    Note("Non-fatal"),
                    Warning(string.Join("\n", preview.Warnings.Take(5)))));
            }
        }

        if (model.ApplyResult is { } applied)
        {
            rows.Add(Row(
                "Migration applied",
                Note($"Imported: {MigratorValues.FormatCountsSummary(applied.Imported)}"),
                Note($"Overwritten: {MigratorValues.FormatCountsSummary(applied.Overwritten)} · Skipped: {MigratorValues.FormatCountsSummary(applied.Skipped)}")));
        }

        return Card(rows.ToArray());
    }

    private static PasswordBox SecretField(string placeholder, string automationId)
    {
        var box = new PasswordBox
        {
            PlaceholderText = placeholder,
            Padding = new Thickness(SettingsLayout.FieldPadding),
            BorderThickness = new Thickness(SettingsLayout.Border),
            MinWidth = FlashTokens.Settings.ControlMinWidth,
        };
        AutomationProperties.SetName(box, placeholder);
        AutomationProperties.SetAutomationId(box, automationId);
        return box;
    }
}
