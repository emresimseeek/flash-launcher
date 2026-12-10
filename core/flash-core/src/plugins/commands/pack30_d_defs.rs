//! Shared command constants for Pack-30 Batch 4 (`PACK30_D`):
//! Offline `.env` Diff & Template Validator and Offline HTTP/cURL & Query-String Inspector.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const ENV_DIFF: Command = grouped(
    "dev.env_diff",
    "Env Diff & Validator",
    &["env diff", "dotenv validate", "env example"],
    CommandAction::ShowList("env_diff"),
    "Validate Env Diff",
    CommandGroup::Pack30D,
);

pub(super) const HTTP_INSPECTOR: Command = grouped(
    "net.http_inspector",
    "HTTP & cURL Inspector",
    &["curl parser", "http inspector", "query string"],
    CommandAction::ShowList("http_inspector"),
    "Inspect HTTP Request",
    CommandGroup::Pack30D,
);
