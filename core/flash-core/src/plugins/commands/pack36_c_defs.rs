//! Shared command constants for Pack-36 Batch 3 (`PACK36_C`):
//! Hosts & Local DNS Profiles and Env & PATH Inspector.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const HOSTS_PROFILES: Command = grouped(
    "network.hosts",
    "Hosts & DNS Profiles",
    &["hosts", "etc hosts", "local dns", "hosts file"],
    CommandAction::ShowList("hosts_profiles"),
    "Open Hosts Profiles",
    CommandGroup::Pack36C,
);

pub(super) const ENV_MANAGER: Command = grouped(
    "dev.env_manager",
    "Env & PATH Inspector",
    &["env", "environment", "path", "variables", "dotenv"],
    CommandAction::ShowList("env_manager"),
    "Open Env & PATH Inspector",
    CommandGroup::Pack36C,
);
