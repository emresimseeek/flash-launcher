//! `flash://` deeplinks: parsing, formatting, and single-row confirmation blocks.
//!
//! Linkable items are opt-in per plugin ([`Plugin::linkable`]) and must pass the same rules as
//! disable-able items while excluding session-ending, data-loss, or all-apps commands.

use std::sync::Arc;

use flash_plugin_protocol::commands::is_valid_command_id;
use flash_plugin_protocol::manifest::id_ok;
use percent_encoding::{percent_decode_str, utf8_percent_encode};

use crate::abi::Scope;
use crate::core::find_plugin;
use crate::devtools::url::UNRESERVED_ENCODE_SET;
use crate::error::Error;
use crate::home::{NEVER_LINKED, NEVER_SUGGESTED};
use crate::plugin::{Plugin, RowScratch};
use crate::results::{BlockBuilder, RecordIn};
use crate::root::disable_able;
use crate::search::LastBlock;

/// The URL scheme for Flash deeplinks, compared without ASCII case.
pub const LINK_SCHEME: &str = "flash";
/// Maximum accepted link length in UTF-8 bytes: bounds percent-decoding work on untrusted input.
pub const MAX_LINK_BYTES: usize = 8192;
/// Maximum decoded text length in UTF-8 bytes: matches the launcher search field cap.
pub const MAX_LINK_TEXT_BYTES: usize = 4096;
/// ABI number for an item confirmation link (`flash://item/<key>`).
pub const LINK_KIND_ITEM: u32 = 1;
/// ABI number for a search link (`flash://search?...`).
pub const LINK_KIND_SEARCH: u32 = 2;

/// Which kind of `flash://` link was parsed. 0 is never valid; append-only.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// Opens one item's confirmation row (`flash://item/<item_key>[?text=<text>]`).
    Item = 1,
    /// Opens a search list (`flash://search[?text=<text>][&scope=root|files]`).
    Search = 2,
}

/// A validated `flash://` link returned by [`crate::Core::link_parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLink {
    /// Whether this link targets an item or a search scope.
    pub kind: LinkKind,
    /// Target scope for a search link; [`Scope::Root`] for an item link.
    pub scope: Scope,
    /// Decoded `text` query parameter; may be empty.
    pub text: String,
    /// Decoded item key (`plugin:stable-id`) for an item link; empty for a search link.
    pub item_key: String,
}

/// Whether `item_key` may be targeted by a `flash://item/...` link and offered Copy Link.
///
/// Requires a valid, disable-able key of a plugin that opted in via [`Plugin::linkable`], and
/// refuses session-ending, data-loss, or all-apps commands.
#[must_use]
pub(crate) fn is_linkable(plugins: &[Arc<dyn Plugin>], item_key: &str) -> bool {
    disable_able(plugins, item_key)
        && !NEVER_SUGGESTED.contains(&item_key)
        && !NEVER_LINKED.contains(&item_key)
        && find_plugin(plugins, item_key).is_some_and(|(_, p, _)| p.linkable())
}

fn decode_utf8(input: &str, what: &'static str) -> Result<String, Error> {
    let decoded = percent_decode_str(input)
        .decode_utf8()
        .map(std::borrow::Cow::into_owned)
        .map_err(|_| Error::InvalidArgument { what })?;
    if decoded.contains('\0') {
        return Err(Error::InvalidArgument { what });
    }
    Ok(decoded)
}

fn decode_text_param(raw: &str) -> Result<String, Error> {
    let decoded = decode_utf8(raw, "link text")?;
    if decoded.len() > MAX_LINK_TEXT_BYTES {
        return Err(Error::InvalidArgument { what: "link text" });
    }
    Ok(decoded)
}

fn parse_item_query(query: &str) -> Result<String, Error> {
    let mut text: Option<String> = None;
    if query.is_empty() {
        return Ok(String::new());
    }
    for part in query.split('&') {
        let (key, val) = part.split_once('=').unwrap_or((part, ""));
        if key == "text" {
            if text.is_some() {
                return Err(Error::InvalidArgument {
                    what: "duplicate link parameter",
                });
            }
            text = Some(decode_text_param(val)?);
        }
    }
    Ok(text.unwrap_or_default())
}

fn parse_search_query(query: &str) -> Result<(Scope, String), Error> {
    let mut scope: Option<Scope> = None;
    let mut text: Option<String> = None;
    if query.is_empty() {
        return Ok((Scope::Root, String::new()));
    }
    for part in query.split('&') {
        let (key, val) = part.split_once('=').unwrap_or((part, ""));
        match key {
            "text" => {
                if text.is_some() {
                    return Err(Error::InvalidArgument {
                        what: "duplicate link parameter",
                    });
                }
                text = Some(decode_text_param(val)?);
            }
            "scope" => {
                if scope.is_some() {
                    return Err(Error::InvalidArgument {
                        what: "duplicate link parameter",
                    });
                }
                let decoded = decode_utf8(val, "link scope")?;
                let parsed = match decoded.as_str() {
                    "root" => Scope::Root,
                    "files" => Scope::Files,
                    _ => return Err(Error::InvalidArgument { what: "link scope" }),
                };
                scope = Some(parsed);
            }
            _ => {}
        }
    }
    Ok((scope.unwrap_or(Scope::Root), text.unwrap_or_default()))
}

/// Parses and validates a `flash://` link without checking whether the item exists now.
pub(crate) fn parse(plugins: &[Arc<dyn Plugin>], url: &str) -> Result<ParsedLink, Error> {
    let not_flash = || Error::InvalidArgument {
        what: "not a Flash link",
    };
    if url.is_empty() || url.len() > MAX_LINK_BYTES || url.contains('#') || url.contains('\0') {
        return Err(not_flash());
    }
    let (scheme, rest) = url.split_once("://").ok_or_else(not_flash)?;
    if !scheme.eq_ignore_ascii_case(LINK_SCHEME) {
        return Err(not_flash());
    }
    let (authority_and_path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = authority_and_path
        .split_once('/')
        .unwrap_or((authority_and_path, ""));

    if host.eq_ignore_ascii_case("item") {
        if path.is_empty() || path.contains('/') {
            return Err(not_flash());
        }
        let item_key = decode_utf8(path, "link item_key")?;
        if !is_linkable(plugins, &item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let text = parse_item_query(query)?;
        Ok(ParsedLink {
            kind: LinkKind::Item,
            scope: Scope::Root,
            text,
            item_key,
        })
    } else if host.eq_ignore_ascii_case("plugin") {
        let mut parts = path.split('/');
        let Some(raw_author) = parts.next() else {
            return Err(not_flash());
        };
        let Some(raw_name) = parts.next() else {
            return Err(not_flash());
        };
        let raw_cmd = parts.next();
        if parts.next().is_some() {
            return Err(not_flash());
        }
        let author = decode_utf8(raw_author, "link plugin")?;
        let name = decode_utf8(raw_name, "link plugin")?;
        let plugin_id = format!("{author}/{name}");
        if !id_ok(&plugin_id) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let item_key = if let Some(raw_cmd) = raw_cmd {
            let cmd = decode_utf8(raw_cmd, "link command")?;
            if !is_valid_command_id(&cmd) {
                return Err(Error::InvalidArgument { what: "item_key" });
            }
            format!("plugins:{plugin_id}#{cmd}")
        } else {
            format!("plugins:{plugin_id}")
        };
        if !is_linkable(plugins, &item_key) {
            return Err(Error::InvalidArgument { what: "item_key" });
        }
        let text = parse_item_query(query)?;
        Ok(ParsedLink {
            kind: LinkKind::Item,
            scope: Scope::Root,
            text,
            item_key,
        })
    } else if host.eq_ignore_ascii_case("search") {
        if !path.is_empty() {
            return Err(not_flash());
        }
        let (scope, text) = parse_search_query(query)?;
        Ok(ParsedLink {
            kind: LinkKind::Search,
            scope,
            text,
            item_key: String::new(),
        })
    } else {
        Err(not_flash())
    }
}

/// Formats an ASCII `flash://item/<percent-encoded item_key>` URL for a linkable item.
pub(crate) fn format_item_link(
    plugins: &[Arc<dyn Plugin>],
    item_key: &str,
) -> Result<String, Error> {
    if !is_linkable(plugins, item_key) {
        return Err(Error::InvalidArgument { what: "item_key" });
    }
    let encoded = utf8_percent_encode(item_key, UNRESERVED_ENCODE_SET);
    Ok(format!("{LINK_SCHEME}://item/{encoded}"))
}

/// Builds a single-row confirmation result block for `item_key` with optional `text` argument.
/// `take_query_no` runs only after the item resolves, so a failed call never cancels a live search.
pub(crate) fn build_item_block(
    plugins: &[Arc<dyn Plugin>],
    item_key: &str,
    text: &str,
    take_query_no: impl FnOnce() -> Result<u64, Error>,
    builder: &mut BlockBuilder,
    last: &mut LastBlock,
) -> Result<crate::results::AlignedBytes, Error> {
    if !is_linkable(plugins, item_key) {
        return Err(Error::InvalidArgument { what: "item_key" });
    }
    if text.len() > MAX_LINK_TEXT_BYTES || text.contains('\0') {
        return Err(Error::InvalidArgument { what: "text" });
    }
    let (_, plugin, stable_id) =
        find_plugin(plugins, item_key).ok_or(Error::InvalidArgument { what: "item_key" })?;
    let view = plugin.view();
    let slot = view
        .slot_of(stable_id)
        .ok_or(Error::NotFound { what: "item" })?;
    let mut scratch = RowScratch::default();
    let row = view
        .item_row_with_arg(slot, text, &mut scratch)
        .ok_or(Error::NotFound { what: "item" })?;

    let query_no = take_query_no()?;
    builder.begin(query_no, 0);
    last.reset(query_no, 0, false, "", "");
    builder.push(&RecordIn {
        slot,
        plugin: plugin.id(),
        kind: row.kind,
        score: 0.0,
        title: row.title,
        subtitle: row.subtitle,
        icon_key: row.icon_key,
        matches: &[],
        accessory: row.accessory,
    })?;
    last.push(plugin.name(), row.stable_id, row.arg);
    last.set_link();
    builder.finish()
}
