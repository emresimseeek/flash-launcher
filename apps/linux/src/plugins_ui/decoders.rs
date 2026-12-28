//! Bounds-checked decoders for `flash-core` plugin, store, page, and form list blocks.

use flash_core::abi::{
    MenuItemKind, PluginMenuItem, PluginSettingKind, PluginState, ReviewPart, StoreLineKind,
};
use flash_core::abi_pages::{FormRecordKind, PageStateKind};
use flash_pages::form::{CompiledField, CompiledForm, CompiledOption, FieldError, FieldKind};
use flash_pages::model::{DocBlock, DocRun, Document};

const LIST_HEADER_LEN: usize = 24;
const LIST_LAYOUT_VERSION: u32 = 1;

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes(slice.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_text(bytes: &[u8], text_offset: usize, field_offset: usize) -> Option<String> {
    let rel = read_u32(bytes, field_offset)? as usize;
    let len = read_u32(bytes, field_offset + 4)? as usize;
    let start = text_offset.checked_add(rel)?;
    let end = start.checked_add(len)?;
    let raw = bytes.get(start..end)?;
    Some(String::from_utf8_lossy(raw).into_owned())
}

fn list_header(bytes: &[u8], min_rec: usize) -> Option<(usize, usize, usize)> {
    if bytes.len() < LIST_HEADER_LEN || read_u32(bytes, 0) != Some(LIST_LAYOUT_VERSION) {
        return None;
    }
    let count = read_u32(bytes, 4)? as usize;
    let rec_size = read_u32(bytes, 8)? as usize;
    let text_offset = read_u32(bytes, 16)? as usize;
    let total_len = read_u32(bytes, 20)? as usize;
    if rec_size < min_rec || total_len > bytes.len() || text_offset > total_len {
        return None;
    }
    let table_end = LIST_HEADER_LEN.checked_add(count.checked_mul(rec_size)?)?;
    if table_end > text_offset {
        return None;
    }
    Some((count, rec_size, text_offset))
}

/// Decoded installed plugin record from `Core::plugin_list` (`PLUGIN_RECORD_V2_LEN = 88`, V1 = 64).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPluginInfo {
    pub state: PluginState,
    pub flags: u32,
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub description: String,
    pub folder: String,
    pub icon_path: String,
    pub detail: String,
    pub version: String,
    pub author: String,
    pub source: String,
}

impl InstalledPluginInfo {
    pub fn has_flag(&self, bit: u32) -> bool {
        self.flags & bit != 0
    }

    pub fn display_name(&self) -> &str {
        if !self.name.is_empty() {
            &self.name
        } else if !self.id.is_empty() {
            &self.id
        } else {
            &self.folder
        }
    }
}

pub fn decode_plugin_state(raw: u32) -> PluginState {
    match raw {
        0 => PluginState::Ready,
        1 => PluginState::Off,
        2 => PluginState::Crashed,
        3 => PluginState::Changed,
        4 => PluginState::Invalid,
        5 => PluginState::NoNode,
        6 => PluginState::OldNode,
        7 => PluginState::NeedsNewerFlash,
        8 => PluginState::NoBuildForOs,
        9 => PluginState::Duplicate,
        10 => PluginState::Loading,
        11 => PluginState::Preparing,
        12 => PluginState::NoBox,
        13 => PluginState::NeedsSetup,
        14 => PluginState::OtherOs,
        15 => PluginState::Downloading,
        16 => PluginState::Revoked,
        17 => PluginState::StartFailed,
        _ => PluginState::Invalid,
    }
}

pub fn decode_plugins(bytes: &[u8]) -> Vec<InstalledPluginInfo> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 64) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(state_raw), Some(flags)) = (read_u32(bytes, base), read_u32(bytes, base + 4))
        else {
            break;
        };
        let (
            Some(id),
            Some(name),
            Some(keyword),
            Some(description),
            Some(folder),
            Some(icon_path),
            Some(detail),
        ) = (
            read_text(bytes, text_offset, base + 8),
            read_text(bytes, text_offset, base + 16),
            read_text(bytes, text_offset, base + 24),
            read_text(bytes, text_offset, base + 32),
            read_text(bytes, text_offset, base + 40),
            read_text(bytes, text_offset, base + 48),
            read_text(bytes, text_offset, base + 56),
        )
        else {
            break;
        };
        let (version, author, source) = if rec_size >= 88 {
            (
                read_text(bytes, text_offset, base + 64).unwrap_or_default(),
                read_text(bytes, text_offset, base + 72).unwrap_or_default(),
                read_text(bytes, text_offset, base + 80).unwrap_or_default(),
            )
        } else {
            (String::new(), String::new(), String::new())
        };
        out.push(InstalledPluginInfo {
            state: decode_plugin_state(state_raw),
            flags,
            id,
            name,
            keyword,
            description,
            folder,
            icon_path,
            detail,
            version,
            author,
            source,
        });
    }
    out
}

/// Decoded item from `Core::plugin_review` (`PLUGIN_REVIEW_RECORD_LEN = 24`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewItemInfo {
    pub part: ReviewPart,
    pub flags: u32,
    pub label: String,
    pub text: String,
}

fn decode_review_part(raw: u32) -> Option<ReviewPart> {
    Some(match raw {
        1 => ReviewPart::Title,
        2 => ReviewPart::Id,
        3 => ReviewPart::Version,
        4 => ReviewPart::Author,
        5 => ReviewPart::Description,
        6 => ReviewPart::Keyword,
        7 => ReviewPart::Kind,
        8 => ReviewPart::Source,
        9 => ReviewPart::Size,
        10 => ReviewPart::RunsAs,
        11 => ReviewPart::Network,
        12 => ReviewPart::Folder,
        13 => ReviewPart::Setting,
        14 => ReviewPart::Script,
        15 => ReviewPart::Platforms,
        16 => ReviewPart::Note,
        17 => ReviewPart::Hash,
        18 => ReviewPart::Confirm,
        19 => ReviewPart::MenuBar,
        20 => ReviewPart::Input,
        21 => ReviewPart::SignIn,
        22 => ReviewPart::Measure,
        _ => return None,
    })
}

pub fn decode_plugin_review(bytes: &[u8]) -> Vec<ReviewItemInfo> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 24) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(part_raw), Some(flags), Some(label), Some(text)) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_text(bytes, text_offset, base + 8),
            read_text(bytes, text_offset, base + 16),
        ) else {
            break;
        };
        if let Some(part) = decode_review_part(part_raw) {
            out.push(ReviewItemInfo {
                part,
                flags,
                label,
                text,
            });
        }
    }
    out
}

/// Decoded item from `Core::plugin_settings` (`PLUGIN_SETTING_RECORD_LEN = 64`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettingInfo {
    pub kind: PluginSettingKind,
    pub flags: u32,
    pub key: String,
    pub title: String,
    pub description: String,
    pub placeholder: String,
    pub value: String,
    pub default_value: String,
    pub choices: Vec<String>,
}

fn decode_setting_kind(raw: u32) -> Option<PluginSettingKind> {
    Some(match raw {
        1 => PluginSettingKind::Text,
        2 => PluginSettingKind::Secret,
        3 => PluginSettingKind::Number,
        4 => PluginSettingKind::Toggle,
        5 => PluginSettingKind::Choice,
        _ => return None,
    })
}

pub fn decode_plugin_settings(bytes: &[u8]) -> Vec<PluginSettingInfo> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 64) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (
            Some(kind_raw),
            Some(flags),
            Some(key),
            Some(title),
            Some(description),
            Some(placeholder),
            Some(value),
            Some(default_value),
            Some(choices_raw),
        ) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_text(bytes, text_offset, base + 8),
            read_text(bytes, text_offset, base + 16),
            read_text(bytes, text_offset, base + 24),
            read_text(bytes, text_offset, base + 32),
            read_text(bytes, text_offset, base + 40),
            read_text(bytes, text_offset, base + 48),
            read_text(bytes, text_offset, base + 56),
        )
        else {
            break;
        };
        if let Some(kind) = decode_setting_kind(kind_raw) {
            let choices = choices_raw
                .split('\n')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            out.push(PluginSettingInfo {
                kind,
                flags,
                key,
                title,
                description,
                placeholder,
                value,
                default_value,
                choices,
            });
        }
    }
    out
}

/// Decoded item from `Core::plugin_entries` (`PLUGIN_ENTRY_RECORD_LEN = 32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEntryInfo {
    pub item_key: String,
    pub title: String,
    pub keyword: String,
    pub subtitle: String,
}

pub fn decode_plugin_entries(bytes: &[u8]) -> Vec<PluginEntryInfo> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 32) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(item_key), Some(title), Some(keyword), Some(subtitle)) = (
            read_text(bytes, text_offset, base),
            read_text(bytes, text_offset, base + 8),
            read_text(bytes, text_offset, base + 16),
            read_text(bytes, text_offset, base + 24),
        ) else {
            break;
        };
        out.push(PluginEntryInfo {
            item_key,
            title,
            keyword,
            subtitle,
        });
    }
    out
}

/// Decodes `Core::plugin_menu` (`PLUGIN_MENU_RECORD_LEN = 40`).
pub fn decode_plugin_menu(bytes: &[u8]) -> Vec<PluginMenuItem> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 40) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (
            Some(kind_raw),
            Some(depth),
            Some(flags),
            Some(snapshot),
            Some(title),
            Some(subtitle),
            Some(icon_path),
        ) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_u32(bytes, base + 8),
            read_u32(bytes, base + 12),
            read_text(bytes, text_offset, base + 16),
            read_text(bytes, text_offset, base + 24),
            read_text(bytes, text_offset, base + 32),
        )
        else {
            break;
        };
        let kind = match kind_raw {
            1 => MenuItemKind::Head,
            2 => MenuItemKind::Item,
            3 => MenuItemKind::Section,
            4 => MenuItemKind::Separator,
            5 => MenuItemKind::Submenu,
            _ => continue,
        };
        out.push(PluginMenuItem {
            kind,
            depth,
            flags,
            snapshot,
            title,
            subtitle,
            icon_path,
        });
    }
    out
}

/// Decoded line from `Core::store_detail_list` (`STORE_DETAIL_LINE_LEN = 16`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreDetailInfo {
    pub kind: StoreLineKind,
    pub flags: u32,
    pub text: String,
}

pub fn decode_store_detail(bytes: &[u8]) -> Vec<StoreDetailInfo> {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 16) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(kind_raw), Some(flags), Some(text)) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_text(bytes, text_offset, base + 8),
        ) else {
            break;
        };
        let kind = match kind_raw {
            0 => StoreLineKind::Title,
            1 => StoreLineKind::Byline,
            2 => StoreLineKind::Paragraph,
            3 => StoreLineKind::Heading,
            4 => StoreLineKind::Item,
            5 => StoreLineKind::ItemNone,
            6 => StoreLineKind::Note,
            7 => StoreLineKind::Warning,
            8 => StoreLineKind::Code,
            _ => continue,
        };
        out.push(StoreDetailInfo { kind, flags, text });
    }
    out
}

/// Decodes `ListKind::PageDocument` (`DOC_RECORD_LEN = 32`) into a `flash_pages::model::Document`.
pub fn decode_page_document(bytes: &[u8]) -> Document {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 32) else {
        return Document::default();
    };
    let mut runs = Vec::with_capacity(count);
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (
            Some(block_raw),
            Some(level),
            Some(block_no),
            Some(style),
            Some(number),
            Some(text),
            Some(target),
        ) = (
            read_u16(bytes, base),
            read_u16(bytes, base + 2),
            read_u32(bytes, base + 4),
            read_u32(bytes, base + 8),
            read_u32(bytes, base + 12),
            read_text(bytes, text_offset, base + 16),
            read_text(bytes, text_offset, base + 24),
        )
        else {
            break;
        };
        let block = match block_raw {
            1 => DocBlock::Title,
            2 => DocBlock::Meta,
            3 => DocBlock::Paragraph,
            4 => DocBlock::Heading,
            5 => DocBlock::Quote,
            6 => DocBlock::ListItem,
            7 => DocBlock::Code,
            8 => DocBlock::Rule,
            9 => DocBlock::TableRow,
            10 => DocBlock::Image,
            11 => DocBlock::Attachment,
            _ => DocBlock::Paragraph,
        };
        runs.push(DocRun {
            block,
            level,
            block_no,
            style,
            number,
            text,
            target,
        });
    }
    Document {
        runs,
        truncated: false,
        approx_bytes: bytes.len(),
    }
}

/// Decodes `ListKind::PageForm` (`FORM_RECORD_LEN = 52`) into a `CompiledForm`.
pub fn decode_page_form(bytes: &[u8]) -> Option<CompiledForm> {
    let (count, rec_size, text_offset) = list_header(bytes, 52)?;
    let mut title = String::new();
    let mut submit_title = String::new();
    let mut fields: Vec<CompiledField> = Vec::new();
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (
            Some(rec_kind),
            Some(field_kind_raw),
            Some(flags),
            Some(field_no),
            Some(limit),
            Some(id),
            Some(f_title),
            Some(value),
            Some(hint),
        ) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_u32(bytes, base + 8),
            read_u32(bytes, base + 12),
            read_u32(bytes, base + 16),
            read_text(bytes, text_offset, base + 20),
            read_text(bytes, text_offset, base + 28),
            read_text(bytes, text_offset, base + 36),
            read_text(bytes, text_offset, base + 44),
        )
        else {
            return None;
        };
        match rec_kind {
            x if x == FormRecordKind::Title as u32 => title = f_title,
            x if x == FormRecordKind::Submit as u32 => submit_title = f_title,
            x if x == FormRecordKind::Field as u32 => {
                let kind = decode_field_kind(field_kind_raw);
                fields.push(CompiledField {
                    field_no,
                    kind,
                    id,
                    title: f_title,
                    flags,
                    limit,
                    max_bytes: u64::from(limit),
                    default_value: value,
                    hint,
                    options: Vec::new(),
                });
            }
            x if x == FormRecordKind::Option as u32 => {
                if let Some(field) = fields.iter_mut().find(|f| f.field_no == field_no) {
                    field.options.push(CompiledOption {
                        value: id,
                        title: f_title,
                        default_selected: flags & flash_pages::form::FIELD_FLAG_DEFAULT_ON != 0,
                    });
                }
            }
            _ => {}
        }
    }
    Some(CompiledForm {
        title,
        submit_title,
        fields,
        approx_bytes: bytes.len(),
    })
}

fn decode_field_kind(raw: u32) -> FieldKind {
    match raw {
        1 => FieldKind::Text,
        2 => FieldKind::TextArea,
        3 => FieldKind::Number,
        4 => FieldKind::Toggle,
        5 => FieldKind::Choice,
        6 => FieldKind::Tags,
        7 => FieldKind::Date,
        8 => FieldKind::Recipients,
        9 => FieldKind::Attachments,
        10 => FieldKind::Description,
        11 => FieldKind::Password,
        12 => FieldKind::FilePicker,
        _ => FieldKind::Text,
    }
}

/// Decoded `ListKind::PageState` (`PAGE_STATE_RECORD_LEN = 24`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DecodedPageState {
    pub errors: Vec<FieldError>,
    pub submitting: bool,
}

pub fn decode_page_state(bytes: &[u8]) -> DecodedPageState {
    let Some((count, rec_size, text_offset)) = list_header(bytes, 24) else {
        return DecodedPageState::default();
    };
    let mut out = DecodedPageState::default();
    for i in 0..count {
        let base = LIST_HEADER_LEN + i * rec_size;
        let (Some(kind_raw), Some(field_no), Some(text)) = (
            read_u32(bytes, base),
            read_u32(bytes, base + 4),
            read_text(bytes, text_offset, base + 8),
        ) else {
            break;
        };
        if kind_raw == PageStateKind::Error as u32 {
            out.errors.push(FieldError {
                field_no,
                message: text,
            });
        } else if kind_raw == PageStateKind::Submitting as u32 {
            out.submitting = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_list_block(kind: u32, rec_size: usize, recs: Vec<u8>, text: &[u8]) -> Vec<u8> {
        let count = recs.len() / rec_size;
        let text_offset = LIST_HEADER_LEN + recs.len();
        let total_len = text_offset + text.len();
        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(&LIST_LAYOUT_VERSION.to_le_bytes());
        out.extend_from_slice(&(count as u32).to_le_bytes());
        out.extend_from_slice(&(rec_size as u32).to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&(text_offset as u32).to_le_bytes());
        out.extend_from_slice(&(total_len as u32).to_le_bytes());
        out.extend_from_slice(&recs);
        out.extend_from_slice(text);
        out
    }

    #[test]
    fn decodes_plugin_v2_and_rejects_truncated_blocks() {
        let mut text = Vec::new();
        let mut push = |s: &str| {
            let off = text.len() as u32;
            text.extend_from_slice(s.as_bytes());
            (off, s.len() as u32)
        };
        let mut recs = Vec::new();
        recs.extend_from_slice(&(PluginState::Ready as u32).to_le_bytes());
        recs.extend_from_slice(&3u32.to_le_bytes());
        for s in [
            "acme/demo",
            "Demo",
            "dm",
            "Desc",
            "/tmp/demo",
            "",
            "",
            "1.0.0",
            "acme",
            "https://example.com/demo.git",
        ] {
            let (off, len) = push(s);
            recs.extend_from_slice(&off.to_le_bytes());
            recs.extend_from_slice(&len.to_le_bytes());
        }
        let block = build_list_block(12, 88, recs, &text);
        let decoded = decode_plugins(&block);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].id, "acme/demo");
        assert_eq!(decoded[0].version, "1.0.0");
        assert_eq!(decoded[0].author, "acme");
        assert!(decode_plugins(&block[..block.len() - 4]).is_empty());
    }

    #[test]
    fn decodes_store_detail_lines() {
        let mut text = Vec::new();
        let msg = b"Reviewed before listing";
        text.extend_from_slice(msg);
        let mut recs = Vec::new();
        recs.extend_from_slice(&(StoreLineKind::Note as u32).to_le_bytes());
        recs.extend_from_slice(&0u32.to_le_bytes());
        recs.extend_from_slice(&0u32.to_le_bytes());
        recs.extend_from_slice(&(msg.len() as u32).to_le_bytes());
        let block = build_list_block(19, 16, recs, &text);
        let lines = decode_store_detail(&block);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].kind, StoreLineKind::Note);
        assert_eq!(lines[0].text, "Reviewed before listing");
    }

    #[test]
    fn decodes_page_form_with_options() {
        let mut text = Vec::new();
        let mut push = |s: &str| {
            let off = text.len() as u32;
            text.extend_from_slice(s.as_bytes());
            (off, s.len() as u32)
        };
        let mut push_rec = |recs: &mut Vec<u8>,
                            kind: u32,
                            fk: u32,
                            fl: u32,
                            no: u32,
                            lim: u32,
                            vals: [&str; 4]| {
            recs.extend_from_slice(&kind.to_le_bytes());
            recs.extend_from_slice(&fk.to_le_bytes());
            recs.extend_from_slice(&fl.to_le_bytes());
            recs.extend_from_slice(&no.to_le_bytes());
            recs.extend_from_slice(&lim.to_le_bytes());
            for v in vals {
                let (o, l) = push(v);
                recs.extend_from_slice(&o.to_le_bytes());
                recs.extend_from_slice(&l.to_le_bytes());
            }
        };
        let mut recs = Vec::new();
        push_rec(
            &mut recs,
            FormRecordKind::Title as u32,
            0,
            0,
            0,
            0,
            ["", "Create", "", ""],
        );
        push_rec(
            &mut recs,
            FormRecordKind::Submit as u32,
            0,
            0,
            0,
            0,
            ["", "Save", "", ""],
        );
        push_rec(
            &mut recs,
            FormRecordKind::Field as u32,
            FieldKind::Choice as u32,
            1,
            0,
            0,
            ["mode", "Mode", "fast", ""],
        );
        push_rec(
            &mut recs,
            FormRecordKind::Option as u32,
            FieldKind::Choice as u32,
            8,
            0,
            0,
            ["fast", "Fast", "", ""],
        );
        let block = build_list_block(23, 52, recs, &text);
        let form = decode_page_form(&block).expect("valid form");
        assert_eq!(form.title, "Create");
        assert_eq!(form.submit_title, "Save");
        assert_eq!(form.fields.len(), 1);
        assert_eq!(form.fields[0].options.len(), 1);
        assert_eq!(form.fields[0].options[0].title, "Fast");
        assert!(form.fields[0].options[0].default_selected);
    }
}
