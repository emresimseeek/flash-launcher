//! flash.h (cbindgen) and the C# P/Invoke bindings (csbindgen), both from the flash-ffi sources.

use crate::{Paths, TaskError, files_with_extension, read};

/// Types the apps read in place but no function signature mentions, so the generators would skip them.
const ALWAYS_INCLUDED: &[&str] = &[
    "FlashResultHeader",
    "FlashResultRecord",
    "FlashTextRef",
    "FlashEventKind",
    "FlashRecordKind",
    "FlashLogLevel",
    "FlashLogSource",
    "FlashActionKind",
    "FlashPick",
    "FlashScope",
    "FlashSearchRequest",
    "FlashAppRecord",
    "FlashAction",
    "FlashSettingKind",
    "FlashSettingInfo",
    "FlashListHeader",
    "FlashListKind",
    "FlashQuicklinkRecord",
    "FlashAliasRecord",
    "FlashHotkeyRecord",
    "FlashBytes",
    "FlashClipItem",
    "FlashClipKind",
    "FlashClipClear",
    "FlashClipRecord",
    "FlashFileChangeKind",
    "FlashFileChange",
    "FlashFileBatch",
    "FlashIndexState",
    "FlashIndexStatus",
    "FlashKeyKind",
    "FlashDecisionKind",
    "FlashExpandMode",
    "FlashKeyDecision",
    "FlashSnippetRecord",
    "FlashShortcutsDangling",
    "FlashPinRecord",
    "FlashRowActionKind",
    "FlashShortcutKey",
    "FlashCommandRecord",
    "FlashRowActionRecord",
    "FlashIndexPriority",
    "FlashAppRecordV2",
    "FlashRowActionRecordV2",
    "FlashRowActionRecordV3",
    "FlashShortcutRecord",
    "FlashIndexRootState",
    "FlashIndexRootRecord",
    "FlashFallbackRecord",
    "FlashFallbackEdit",
    "FlashPluginState",
    "FlashPluginRecord",
    "FlashPluginActionEvent",
    "FlashProgramOutcome",
    "FlashProgramDone",
    "FlashProcessRecord",
    "FlashAudioTransport",
    "FlashAudioDeviceRecord",
    "FlashTimerRecord",
    "FlashWindowAnchor",
    "FlashWindowUnit",
    "FlashWindowCommandRecord",
    "FlashWindowCommandRecordV2",
    "FlashWindowLayoutRecord",
    "FlashWindowLayoutEntryRecord",
    "FlashDisabledRecord",
    "FlashRootSourceRecord",
    "FlashQueryRecord",
    "FlashSnippetRenderRecord",
    "FlashLinkRecord",
    "FlashSecretOutcome",
    "FlashSecretKind",
    "FlashSecretReady",
    "FlashVaultStatus",
    "FlashVaultState",
    "FlashSnippetRecordV2",
    "FlashQuicklinkRecordV2",
    "FlashArgumentRecord",
    "FlashQuicklinkRenderRecord",
    "FlashQuicklinkRenderRecordV2",
    "FlashClipWindowRecord",
    "FlashQrRecord",
    "FlashImportSource",
    "FlashImportStatus",
    "FlashExportKind",
    "FlashImportItemRecord",
    "FlashExportRecord",
    "FlashHostServices",
    "FlashAccountChange",
    "FlashAccountState",
    "FlashAccountReason",
    "FlashAccountRecord",
    "FlashReviewPart",
    "FlashPluginSettingKind",
    "FlashPluginReviewRecord",
    "FlashPluginRecordV2",
    "FlashPluginSettingRecord",
    "FlashPluginEntryRecord",
    "FlashSyncState",
    "FlashSyncReason",
    "FlashSyncRequest",
    "FlashSyncConflictAction",
    "FlashSyncItemKind",
    "FlashSyncRecord",
    "FlashSyncConflictRecord",
    "FlashStoreLineKind",
    "FlashStoreNoticeKind",
    "FlashStoreDetailLine",
    "FlashStoreNoticeEvent",
    "FlashLayoutKind",
    "FlashLayoutRecordKind",
    "FlashLayoutRecord",
    "FlashImageOpenState",
    "FlashImageType",
    "FlashPageKind",
    "FlashDocBlock",
    "FlashDocRecord",
    "FlashFormRecordKind",
    "FlashFormFieldKind",
    "FlashFormRecord",
    "FlashPageStateKind",
    "FlashPageStateRecord",
    "FlashPageEvent",
    "FlashImageEvent",
    "FlashPluginToastEvent",
    "FlashFormValue",
    "FlashPluginMenuItemKind",
    "FlashPluginMenuItemRecord",
    "FlashBookmarkSource",
    "FlashBookmarkRecord",
    "FlashBrowserTabsState",
    "FlashBrowserTab",
    "FlashBrowserState",
    "FlashBrowserTabsFeed",
    "FlashWebTarget",
    "FlashWebCheck",
    "FlashWebVisit",
    "FlashOAuthState",
    "FlashOAuthReason",
    "FlashOAuthGrantRecord",
    "FlashImageTextPurpose",
    "FlashImageTextLevel",
    "FlashImageTextStatus",
    "FlashImageTextRequest",
    "FlashCalendarProvider",
    "FlashCalendarAccountState",
    "FlashCalendarReason",
    "FlashCalendarChange",
    "FlashCalendarAccountRecord",
    "FlashCalendarRecord",
    "FlashCalendarEventRecord",
    "FlashTaskPriority",
    "FlashNoteRecord",
    "FlashNoteInput",
    "FlashTaskRecord",
    "FlashTaskInput",
    "FlashPluginHostOp",
    "FlashPluginHostReplyStatus",
    "FlashPluginHostCallEvent",
    "FlashPluginEnv",
];

pub fn header(paths: &Paths) -> Result<Vec<u8>, TaskError> {
    let config =
        cbindgen::Config::from_file(paths.core.join("cbindgen.toml")).map_err(TaskError::Config)?;
    let bindings = cbindgen::Builder::new()
        .with_config(config)
        .with_crate(paths.ffi_crate())
        .generate()
        .map_err(|e| TaskError::Generator(format!("cbindgen: {e}")))?;
    let mut out = Vec::new();
    bindings.write(&mut out);
    Ok(out)
}

pub fn bindings(paths: &Paths) -> Result<Vec<u8>, TaskError> {
    // csbindgen can only write to a file, so it writes under target/ and we read it back.
    let scratch = paths.target.join("xtask").join("NativeMethods.g.cs");
    // A non-inline `mod` is invisible to csbindgen unless its file is passed explicitly.
    let mut builder = csbindgen::Builder::default();
    for file in files_with_extension(&paths.ffi_crate().join("src"), "rs")? {
        builder = builder.input_extern_file(file);
    }
    builder
        .csharp_dll_name("flash_ffi")
        .csharp_namespace("Flash.Core.Native")
        .csharp_class_name("NativeMethods")
        .csharp_file_header("// Generated by `cargo xtask gen` from core/flash-ffi.")
        .csharp_generate_const_filter(|name| name.starts_with("FLASH_"))
        .always_included_types(ALWAYS_INCLUDED)
        .generate_csharp_file(&scratch)
        .map_err(|e| TaskError::Generator(format!("csbindgen: {e}")))?;
    Ok(read(&scratch)?.into_bytes())
}

/// First differing line plus line counts, enough to see what changed without a diff tool.
pub fn diff_summary(committed: &[u8], fresh: &[u8]) -> String {
    let committed = String::from_utf8_lossy(committed);
    let fresh = String::from_utf8_lossy(fresh);
    let old: Vec<&str> = committed.lines().collect();
    let new: Vec<&str> = fresh.lines().collect();
    let first = old
        .iter()
        .zip(&new)
        .position(|(a, b)| a != b)
        .unwrap_or(old.len().min(new.len()));
    format!(
        "committed: {} lines, generated: {} lines; first difference at line {}:\n  committed: {}\n  generated: {}",
        old.len(),
        new.len(),
        first + 1,
        old.get(first).copied().unwrap_or("<end of file>"),
        new.get(first).copied().unwrap_or("<end of file>"),
    )
}
