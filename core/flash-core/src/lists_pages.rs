//! List block builders for plugin layouts, compiled documents, forms, and page state.

use flash_pages::form::{CompiledForm, FIELD_FLAG_DEFAULT_ON};
use flash_pages::model::Document;

use crate::abi_pages::{FormRecordKind, LayoutRecord, PageStateRecord};
use crate::error::Error;
use crate::lists::{ListBuilder, ListKind};
use crate::results::AlignedBytes;

/// Bytes in a `FlashLayoutRecord`: `{kind, flags, row, count, text, ref}`.
pub const LAYOUT_RECORD_LEN: usize = 32;
/// Bytes in a `FlashDocRecord`: `{block u16, level u16, block_no, style, number, text, target}`.
pub const DOC_RECORD_LEN: usize = 32;
/// Bytes in a `FlashFormRecord`: `{kind, field_kind, flags, field_no, limit, id, title, value, hint}`.
pub const FORM_RECORD_LEN: usize = 52;
/// Bytes in a `FlashPageStateRecord`: `{kind, field_no, text, value}`.
pub const PAGE_STATE_RECORD_LEN: usize = 24;

/// Encodes layout records (`SECTION` and `ITEM`) into a `ListKind::BlockLayout` block.
pub fn build_block_layout_list(records: &[LayoutRecord]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::BlockLayout, LAYOUT_RECORD_LEN);
    for rec in records {
        b.u32(rec.kind as u32);
        b.u32(rec.flags);
        b.u32(rec.row);
        b.u32(rec.count);
        b.text(&rec.text)?;
        b.text(&rec.image_ref)?;
        b.end_record()?;
    }
    b.finish()
}

/// Encodes a compiled [`Document`] into a `ListKind::PageDocument` block.
pub fn build_page_document_list(doc: &Document) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::PageDocument, DOC_RECORD_LEN);
    for run in &doc.runs {
        let block_and_level = u32::from(run.block as u16) | (u32::from(run.level) << 16);
        b.u32(block_and_level);
        b.u32(run.block_no);
        b.u32(run.style);
        b.u32(run.number);
        b.text(&run.text)?;
        b.text(&run.target)?;
        b.end_record()?;
    }
    b.finish()
}

/// Encodes a [`CompiledForm`] into a `ListKind::PageForm` block.
pub fn build_page_form_list(form: &CompiledForm) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::PageForm, FORM_RECORD_LEN);
    // Title record.
    b.u32(FormRecordKind::Title as u32);
    b.u32(0);
    b.u32(0);
    b.u32(0);
    b.u32(0);
    b.text("")?;
    b.text(&form.title)?;
    b.text("")?;
    b.text("")?;
    b.end_record()?;

    // Submit label record.
    b.u32(FormRecordKind::Submit as u32);
    b.u32(0);
    b.u32(0);
    b.u32(0);
    b.u32(0);
    b.text("")?;
    b.text(&form.submit_title)?;
    b.text("")?;
    b.text("")?;
    b.end_record()?;

    for field in &form.fields {
        b.u32(FormRecordKind::Field as u32);
        b.u32(field.kind as u32);
        b.u32(field.flags);
        b.u32(field.field_no);
        b.u32(field.limit);
        b.text(&field.id)?;
        b.text(&field.title)?;
        b.text(&field.default_value)?;
        b.text(&field.hint)?;
        b.end_record()?;

        for opt in &field.options {
            b.u32(FormRecordKind::Option as u32);
            b.u32(field.kind as u32);
            b.u32(if opt.default_selected {
                FIELD_FLAG_DEFAULT_ON
            } else {
                0
            });
            b.u32(field.field_no);
            b.u32(0);
            b.text(&opt.value)?;
            b.text(&opt.title)?;
            b.text("")?;
            b.text("")?;
            b.end_record()?;
        }
    }
    b.finish()
}

/// Encodes [`PageStateRecord`]s into a `ListKind::PageState` block.
pub fn build_page_state_list(records: &[PageStateRecord]) -> Result<AlignedBytes, Error> {
    let mut b = ListBuilder::new(ListKind::PageState, PAGE_STATE_RECORD_LEN);
    for rec in records {
        b.u32(rec.kind as u32);
        b.u32(rec.field_no);
        b.text(&rec.text)?;
        b.text(&rec.value)?;
        b.end_record()?;
    }
    b.finish()
}
