//! Shared command constants for Pack-30 Batch 3 (`PACK30_C`):
//! Offline Markdown Table/TOC/Links Formatter and IPv4/IPv6 CIDR Subnet Calculator.

use super::table::grouped;
use super::{Command, CommandAction, CommandGroup};

pub(super) const MARKDOWN_TOOLS: Command = grouped(
    "dev.markdown_tools",
    "Markdown Formatter",
    &["markdown table", "markdown toc", "extract links"],
    CommandAction::ShowList("markdown_tools"),
    "Format Markdown",
    CommandGroup::Pack30C,
);

pub(super) const SUBNET_CALC: Command = grouped(
    "net.subnet_calc",
    "CIDR Subnet Calculator",
    &["subnet", "cidr", "ipv4 mask", "ipv6 prefix"],
    CommandAction::ShowList("subnet_calc"),
    "Calculate Subnet",
    CommandGroup::Pack30C,
);
