//! Rule-based Folder Automation / Mini Hazel (`Scope::FolderRules`, `PluginId::FOLDER_RULES`).
//!
//! Persists folder organization rules in `<data_dir>/folder_rules.json`, previews every matching
//! file non-destructively (dry-run), executes moves/copies/renames safely with root and traversal
//! protection, and keeps an undo journal for the most recent execution.

mod engine;
mod plugin;

pub use engine::{
    ExecutionSummary, FolderRule, FolderRulesState, MAX_FOLDER_RULES, PlannedOp, RuleAction,
    is_forbidden_system_dir, validate_rule_dir,
};
pub use plugin::FolderRulesPlugin;
