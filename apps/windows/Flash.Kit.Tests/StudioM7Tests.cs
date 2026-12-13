using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Look;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

internal sealed class FakeStudioHost : IStudioHost
{
    public List<string> Copied { get; } = [];

    public List<string> CopiedConcealed { get; } = [];

    public List<CustomThemePalette?> AppliedThemes { get; } = [];

    public List<WidgetsSnapshot> WidgetSnapshots { get; } = [];

    public List<WidgetActionOutcome> DispatchedOutcomes { get; } = [];

    public void Copy(string text, Action<string?> done)
    {
        Copied.Add(text);
        done(null);
    }

    public void CopyConcealed(string text, Action<string?> done)
    {
        CopiedConcealed.Add(text);
        done(null);
    }

    public void ApplyCustomTheme(CustomThemePalette? palette) => AppliedThemes.Add(palette);

    public void OnWidgetsChanged(WidgetsSnapshot snapshot) => WidgetSnapshots.Add(snapshot);

    public void DispatchWidgetOutcome(WidgetActionOutcome outcome) => DispatchedOutcomes.Add(outcome);
}

/// <summary>
/// Milestone M7 (v0.2.0: Theme Studio &amp; .flashtheme, Opt-In Root Search Widgets, Scheduled Encrypted Backups,
/// BYO-Folder Sync, and Cloud Sync Client-Side E2EE) hermetic real-core tests on Windows.
/// </summary>
public sealed class StudioM7Tests
{
    private static (Flash.Core.Core Core, CoreClient Client) HermeticCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    // 1. Theme Studio & .flashtheme CRUD, WCAG AA contrast, CustomThemePalette & ActiveTheme recoloring.

    [Fact]
    public void ThemeStudioCrudContrastExportImportAndCustomPaletteRecoloringWorkEndToEnd()
    {
        using var scratch = new Scratch("studio-themes");
        var (core, client) = HermeticCore(scratch);
        try
        {
            using (core)
            {
                var host = new FakeStudioHost();
                var lines = new List<string>();
                var controller = new StudioController(new CoreStudio(client), host, lines.Add);
                _ = controller.Refresh();

                // Starter dark theme passes WCAG 2.1 AA and resolves all 31 semantic roles.
                var doc = StudioValues.StarterTheme("aurora-night", "Aurora Night");
                doc.Author = "Flash Tester";
                var preview = controller.PreviewTheme(doc, applyLive: true);
                Assert.NotNull(preview);
                Assert.True(preview!.Contrast.PassesAa);
                Assert.Equal(6, preview.Contrast.Checks.Count);
                Assert.Equal(31, preview.Resolved.RolesRgb.Count);
                Assert.NotNull(controller.LivePreview);
                Assert.NotEmpty(host.AppliedThemes);

                // Low-contrast draft fails WCAG 2.1 AA (without throwing).
                var lowContrast = StudioValues.StarterTheme("low-contrast", "Low Contrast");
                lowContrast.Palette.Surface = "#181818";
                lowContrast.Palette.TextPrimary = "#2A2A2A";
                var lowPreview = controller.PreviewTheme(lowContrast, applyLive: false);
                Assert.NotNull(lowPreview);
                Assert.False(lowPreview!.Contrast.PassesAa);

                // Save, list, get, activate, export, delete, re-import.
                var saved = controller.SaveTheme(doc);
                Assert.NotNull(saved);
                Assert.Equal("aurora-night", saved!.Theme.Id);
                Assert.True(saved.Contrast.PassesAa);

                var listed = controller.ListThemes();
                Assert.NotNull(listed);
                Assert.Contains(listed!.Themes, t => t.Id == "aurora-night");

                var loaded = controller.GetTheme("aurora-night");
                Assert.NotNull(loaded);
                Assert.Equal("Aurora Night", loaded!.Name);

                var activated = controller.ActivateTheme("aurora-night");
                Assert.NotNull(activated);
                Assert.Equal("aurora-night", activated!.ActiveThemeId);
                Assert.NotNull(activated.Resolved);
                Assert.Equal("aurora-night", controller.Current.Themes.ActiveThemeId);

                // CustomThemePalette + ThemeResolution + ActiveTheme + TokenColor remapping.
                var customPalette = activated.Resolved!.ToCustomPalette(ActiveTheme.NextRevision());
                Assert.Equal("aurora-night", customPalette.Id);
                Assert.True(customPalette.IsDark);
                Assert.Equal(0x101622u, customPalette.Rgb(ColorRole.BgWindow));
                Assert.Equal(0x529BFFu, customPalette.Rgb(ColorRole.AccentFill));
                Assert.Equal(Enum.GetValues<ColorRole>().Length, customPalette.Roles.Count);

                var resolution1 = ThemeResolution.FromCustom(customPalette, customPalette.Revision);
                Assert.True(ActiveTheme.Set(resolution1));
                Assert.False(ActiveTheme.Set(resolution1));

                // Bumping revision triggers ActiveTheme.Set == true for live preview repaints.
                var revisedPalette = customPalette.WithRevision(ActiveTheme.NextRevision());
                var resolution2 = ThemeResolution.FromCustom(revisedPalette, revisedPalette.Revision);
                Assert.True(ActiveTheme.Set(resolution2));

                var remappedBg = TokenColor.For(FlashTokens.Color.Bg.Window, dark: true);
                Assert.Equal(0x10, remappedBg.R);
                Assert.Equal(0x16, remappedBg.G);
                Assert.Equal(0x22, remappedBg.B);

                // Export to canonical .flashtheme JSON, copy to clipboard, delete, then re-import.
                var exported = controller.ExportTheme("aurora-night", copyToClipboard: true);
                Assert.NotNull(exported);
                Assert.Equal("aurora-night.flashtheme", exported!.FileName);
                Assert.Contains("\"flash-theme\"", exported.Json, StringComparison.Ordinal);
                Assert.Equal(exported.Json, host.Copied[^1]);

                var deleted = controller.DeleteTheme("aurora-night");
                Assert.NotNull(deleted);
                Assert.True(deleted!.Ok);
                Assert.True(deleted.ClearedActive);
                Assert.Equal("", controller.Current.Themes.ActiveThemeId);

                var reimported = controller.ImportTheme(exported.Json);
                Assert.NotNull(reimported);
                Assert.Equal("aurora-night", reimported!.Theme.Id);
            }
        }
        finally
        {
            _ = ActiveTheme.Set(ThemeResolution.Default);
        }
    }

    // 2. Opt-In Root Search Widgets: default-off invariant, enable, reorder, live snapshot, action dispatch.

    [Fact]
    public void RootSearchWidgetsDefaultOffAndSupportEnableReorderAndActions()
    {
        using var scratch = new Scratch("studio-widgets");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var host = new FakeStudioHost();
            var controller = new StudioController(new CoreStudio(client), host, _ => { });
            var services = new SettingsServices { Studio = controller, CopyText = _ => { } };
            using var page = new ThemeStudioPageModel(client, services);
            page.Reload();

            Assert.Equal(["theme_studio", "widgets"], ThemeStudioPageModel.Sections);
            Assert.Equal("theme_studio", SettingsTarget.ThemeStudioPage);

            // Strict minimalist invariant: [widgets] enabled = false by default -> 0 cards!
            Assert.False(page.Widgets.Enabled);
            Assert.Empty(page.Widgets.Cards);
            Assert.Null(controller.ActivateWidgetSlot(1));

            // Enable widgets -> live cards populate with 1-based slots 1..N.
            Assert.True(page.SetWidgetsEnabled(true));
            Assert.True(page.Widgets.Enabled);
            Assert.NotEmpty(page.Widgets.Cards);
            Assert.Equal((byte)1, page.Widgets.Cards[0].Slot);
            Assert.Equal("next_event", page.Widgets.Cards[0].Id);

            // Reorder: move focus up & toggle pinned_notes off.
            Assert.True(page.MoveWidget("focus", -1));
            Assert.Equal("focus", page.Widgets.Order[1]);
            Assert.True(page.ToggleWidget("pinned_notes"));
            Assert.DoesNotContain("pinned_notes", page.Widgets.Order);

            // Action routing through real core for slot 1 and media widget.
            var slot1Outcome = controller.ActivateWidgetSlot(1);
            Assert.NotNull(slot1Outcome);
            Assert.Equal("flash_command", slot1Outcome!.Dispatch);
            Assert.Equal("calendar", slot1Outcome.Target);

            var mediaOutcome = controller.RunWidgetAction("now_playing", "media_toggle");
            Assert.NotNull(mediaOutcome);
            Assert.Equal("system", mediaOutcome!.Dispatch);
            Assert.Equal("play_pause", mediaOutcome.Target);
            Assert.True(host.DispatchedOutcomes.Count >= 2);

            // Turning back off returns 0 cards again.
            Assert.True(page.SetWidgetsEnabled(false));
            Assert.False(page.Widgets.Enabled);
            Assert.Empty(page.Widgets.Cards);
        }
    }

    // 3. Scheduled Encrypted Local Backups (.flashbackup): encrypt, preview, wrong-passphrase rejection, restore, redaction.

    [Fact]
    public void EncryptedBackupsEncryptPreviewRejectWrongPassphraseRestoreAndNeverLeakPassphrase()
    {
        const string secretPassphrase = "correct-horse-battery-staple-99";
        using var scratch = new Scratch("studio-backup");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var host = new FakeStudioHost();
            var lines = new List<string>();
            var controller = new StudioController(new CoreStudio(client), host, lines.Add);
            var services = new SettingsServices { Studio = controller, CopyText = _ => { } };
            using var page = new BackupSyncPageModel(client, services);
            page.Reload();

            Assert.Equal(["backup", "byo_sync", "sync_e2ee"], BackupSyncPageModel.Sections);
            Assert.False(page.Backup.Enabled);
            Assert.False(page.Backup.HasSavedPassphrase);

            // Seed a snippet and a custom theme so the backup carries real user data.
            _ = client.AddSnippet("Deploy Cmd", "!deploy", "deploy-secret-body-42");
            var themeDoc = StudioValues.StarterTheme("backup-theme", "Backup Theme");
            Assert.NotNull(controller.SaveTheme(themeDoc));

            // Save passphrase in in-memory OS vault and verify zero leakage in StudioStateJson or status lines.
            Assert.False(page.SaveBackupPassphrase("short"));
            Assert.NotNull(page.ErrorOf("backup_passphrase"));
            Assert.True(page.SaveBackupPassphrase(secretPassphrase));
            Assert.True(page.Backup.HasSavedPassphrase);

            var rawState = client.StudioStateJson();
            Assert.DoesNotContain(secretPassphrase, rawState, StringComparison.Ordinal);

            // Create encrypted .flashbackup using saved passphrase.
            var created = page.BackupNow();
            Assert.NotNull(created);
            Assert.True(created!.Ok);
            Assert.EndsWith(".flashbackup", created.FileName, StringComparison.Ordinal);
            Assert.True(File.Exists(created.Path));
            var onDisk = File.ReadAllText(created.Path);
            Assert.DoesNotContain("deploy-secret-body-42", onDisk, StringComparison.Ordinal);
            Assert.DoesNotContain(secretPassphrase, onDisk, StringComparison.Ordinal);

            // Wrong passphrase must fail preview cleanly.
            Assert.Null(page.PreviewBackup(created.Path, "totally-wrong-passphrase"));
            Assert.NotNull(page.ErrorOf("backup_restore"));

            // Correct passphrase succeeds and reports authenticated counts.
            var preview = page.PreviewBackup(created.Path, secretPassphrase);
            Assert.NotNull(preview);
            Assert.True(preview!.Counts.Snippets >= 1);
            Assert.True(preview.Counts.Themes >= 1);

            // Delete the snippet and custom theme, then restore from encrypted archive.
            var existingSnippet = Assert.Single(client.GetSnippets(), s => s.Name == "Deploy Cmd");
            client.RemoveSnippet(existingSnippet.Id);
            Assert.NotNull(controller.DeleteTheme("backup-theme"));
            Assert.DoesNotContain(client.GetSnippets(), s => s.Name == "Deploy Cmd");

            Assert.True(page.RestoreBackup(created.Path, secretPassphrase));
            Assert.Contains(client.GetSnippets(), s => s.Name == "Deploy Cmd");
            Assert.NotNull(controller.GetTheme("backup-theme"));

            // Battery state & schedule validation.
            var battery = controller.SetBatteryState(true);
            Assert.NotNull(battery);
            Assert.True(battery!.OnBattery);
            Assert.False(page.SetBackupSchedule("hourly"));
            Assert.True(page.SetBackupSchedule("daily"));
            Assert.Equal("daily", page.Backup.Schedule);

            // Clear saved passphrase.
            Assert.True(page.ClearBackupPassphrase());
            Assert.False(page.Backup.HasSavedPassphrase);

            // Status lines must never leak the passphrase.
            Assert.DoesNotContain(lines, l => l.Contains(secretPassphrase, StringComparison.Ordinal));
        }
    }

    // 4. BYO-Folder Sync: set folder, sync push, second core pull, conflicts listing.

    [Fact]
    public void ByoFolderSyncPushesAndPullsAcrossTwoHermeticCores()
    {
        using var scratchA = new Scratch("studio-byo-a");
        using var scratchB = new Scratch("studio-byo-b");
        using var syncFolder = new Scratch("studio-byo-shared");

        var (coreA, clientA) = HermeticCore(scratchA);
        var (coreB, clientB) = HermeticCore(scratchB);
        using (coreA)
        using (coreB)
        {
            var ctrlA = new StudioController(new CoreStudio(clientA), new FakeStudioHost(), _ => { });
            var ctrlB = new StudioController(new CoreStudio(clientB), new FakeStudioHost(), _ => { });
            _ = ctrlA.Refresh();
            _ = ctrlB.Refresh();

            var theme = StudioValues.StarterTheme("synced-theme", "Synced Theme");
            Assert.NotNull(ctrlA.SaveTheme(theme));

            var folderA = ctrlA.SetByoSyncFolder(syncFolder.Path, enabled: true);
            Assert.NotNull(folderA);
            Assert.True(folderA!.Ok);
            Assert.True(folderA.Enabled);

            var pushRes = ctrlA.ByoSyncNow();
            Assert.NotNull(pushRes);
            Assert.True(pushRes!.Ok);
            Assert.True(pushRes.Pushed > 0);
            Assert.True(File.Exists(Path.Combine(syncFolder.Path, "manifest.json")));
            Assert.True(File.Exists(Path.Combine(syncFolder.Path, "flash-sync-v1.json")));

            // Device B configures the same sync folder and pulls the custom theme.
            var folderB = ctrlB.SetByoSyncFolder(syncFolder.Path, enabled: true);
            Assert.NotNull(folderB);
            var pullRes = ctrlB.ByoSyncNow();
            Assert.NotNull(pullRes);
            Assert.True(pullRes!.Ok);
            Assert.True(pullRes.Pulled > 0);
            Assert.NotNull(ctrlB.GetTheme("synced-theme"));
            Assert.Empty(ctrlB.ListByoConflicts());
        }
    }

    // 5. Cloud Sync Client-Side E2EE: enable, recovery key redaction, export, disable+delete, unlock.

    [Fact]
    public void CloudSyncE2eeEnableExportDisableUnlockAndNeverLeakRecoveryKey()
    {
        using var scratch = new Scratch("studio-e2ee");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var host = new FakeStudioHost();
            var lines = new List<string>();
            var controller = new StudioController(new CoreStudio(client), host, lines.Add);
            var services = new SettingsServices { Studio = controller, CopyText = t => host.Copy(t, _ => { }) };
            var page = new BackupSyncPageModel(client, services);
            page.Reload();

            Assert.False(page.CloudE2ee.Enabled);
            Assert.False(page.CloudE2ee.HasLocalKey);

            // Enable E2EE -> generates 256-bit Master Key & returns Crockford Base32 Recovery Key.
            var enabled = page.EnableE2ee();
            Assert.NotNull(enabled);
            Assert.True(enabled!.Enabled);
            Assert.StartsWith("FLSH-", enabled.RecoveryKey, StringComparison.Ordinal);
            Assert.Equal(8, enabled.KeyFingerprint.Length);
            Assert.True(page.CloudE2ee.Enabled);
            Assert.True(page.CloudE2ee.HasLocalKey);
            Assert.Equal(enabled.KeyFingerprint, page.CloudE2ee.KeyFingerprint);
            Assert.Equal(enabled.RecoveryKey, page.DisplayedRecoveryKey);

            // Redaction: ToString(), StudioStateJson(), and status lines NEVER leak the recovery key.
            Assert.DoesNotContain(enabled.RecoveryKey, enabled.ToString(), StringComparison.Ordinal);
            Assert.DoesNotContain(enabled.RecoveryKey, client.StudioStateJson(), StringComparison.Ordinal);
            Assert.DoesNotContain(lines, l => l.Contains(enabled.RecoveryKey, StringComparison.Ordinal));

            // Export returns the exact same recovery key and also redacts ToString().
            var exported = page.ExportRecoveryKey();
            Assert.NotNull(exported);
            Assert.Equal(enabled.RecoveryKey, exported!.RecoveryKey);
            Assert.Equal(enabled.KeyFingerprint, exported.KeyFingerprint);
            Assert.DoesNotContain(exported.RecoveryKey, exported.ToString(), StringComparison.Ordinal);

            // Copy sends recovery key via concealed clipboard path without leaking to status lines.
            page.CopyDisplayedRecoveryKey();
            Assert.Equal(enabled.RecoveryKey, host.CopiedConcealed[^1]);
            Assert.Empty(host.Copied);
            Assert.DoesNotContain(lines, l => l.Contains(enabled.RecoveryKey, StringComparison.Ordinal));

            // Disable + delete local key clears state and displayed key.
            Assert.True(page.DisableE2ee(deleteKey: true));
            Assert.False(page.CloudE2ee.Enabled);
            Assert.False(page.CloudE2ee.HasLocalKey);
            Assert.Null(page.DisplayedRecoveryKey);

            // Invalid recovery key rejected.
            Assert.False(page.UnlockE2ee("FLSH-0000-0000-0000"));
            Assert.NotNull(page.ErrorOf("e2ee"));

            // Valid recovery key restores local key with identical fingerprint.
            Assert.True(page.UnlockE2ee(enabled.RecoveryKey));
            Assert.True(page.CloudE2ee.Enabled);
            Assert.True(page.CloudE2ee.HasLocalKey);
            Assert.Equal(enabled.KeyFingerprint, page.CloudE2ee.KeyFingerprint);

            // Disposing page clears any displayed recovery key.
            _ = page.ExportRecoveryKey();
            Assert.NotNull(page.DisplayedRecoveryKey);
            page.Dispose();
            Assert.Null(page.DisplayedRecoveryKey);
        }
    }

    // 6. All 5 studio.* built-in commands & RowGlyphs.

    [Theory]
    [InlineData("studio.theme_studio", "Edit")]
    [InlineData("studio.widgets", "ViewAll")]
    [InlineData("studio.backup_now", "SaveLocal")]
    [InlineData("studio.byo_sync_now", "SyncFolder")]
    [InlineData("studio.e2ee_settings", "Permissions")]
    public void EveryStudioCommandHasItsDedicatedRowGlyph(string key, string expectedSymbol)
    {
        Assert.True(RowGlyphs.ByIconKey.TryGetValue(key, out var symbol), $"missing glyph for {key}");
        Assert.Equal(expectedSymbol, symbol);
        Assert.NotEqual(RowGlyphs.CommandFallback, symbol);
        Assert.Contains(symbol, RowGlyphs.AllNames);
        Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, key));
    }

    [Fact]
    public void CoreListsAllFiveStudioCommands()
    {
        using var scratch = new Scratch("studio-commands");
        var (core, _) = HermeticCore(scratch);
        using (core)
        {
            var keys = core.CommandList()
                .Select(c => c.IconKey)
                .Where(k => k.StartsWith("studio.", StringComparison.Ordinal))
                .ToHashSet(StringComparer.Ordinal);
            foreach (var expected in new[]
            {
                "studio.theme_studio",
                "studio.widgets",
                "studio.backup_now",
                "studio.byo_sync_now",
                "studio.e2ee_settings",
            })
            {
                Assert.Contains(expected, keys);
            }
        }
    }
}
