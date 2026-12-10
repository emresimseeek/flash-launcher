//! Layout record encoder for API 1.14 composable native visual primitives.

use flash_plugin_protocol::rich_ui::ListFilter;
use flash_plugin_protocol::row::CheckedRow;
use flash_plugin_protocol::visuals::{BackdropToken, CheckedRowVisual, FilterStyle, RowDisclosure};

use super::layout::RichLayoutExtras;
use crate::abi_pages::{
    BlockLayoutInfo, LAYOUT_FLAG_FILTER_TABS, LAYOUT_FLAG_HAS_FILTER, LAYOUT_FLAG_MULTILINE_INPUT,
    LayoutRecord, LayoutRecordKind,
};

/// Appends API 1.14 visual primitive records (`LayoutRecordKind` 12..=25), multi-filter headers,
/// backdrop, block progress, and multiline flag when `FLASH_CONFIG_FLAG2_PLUGIN_VISUALS` is on.
pub(super) fn append_visual_records(
    rows: &[CheckedRow],
    extras: RichLayoutExtras<'_>,
    info: &mut BlockLayoutInfo,
    records: &mut Vec<LayoutRecord>,
) {
    if extras.filter.is_some_and(|f| f.style == FilterStyle::Tabs) {
        info.flags |= LAYOUT_FLAG_FILTER_TABS;
    }
    if extras.multiline {
        info.flags |= LAYOUT_FLAG_MULTILINE_INPUT;
    }
    append_multi_filters(extras.filters, info, records);
    if let Some(bg) = extras.backdrop
        && bg != BackdropToken::Default
    {
        records.push(LayoutRecord {
            kind: LayoutRecordKind::Backdrop,
            flags: bg.as_u32(),
            row: 0,
            count: 0,
            text: bg.as_str().to_owned(),
            image_ref: String::new(),
        });
    }
    if let Some(prog) = extras.progress {
        records.push(LayoutRecord {
            kind: LayoutRecordKind::Progress,
            flags: prog.tone.as_u32(),
            row: 0,
            count: u32::from(prog.permille.min(1000)),
            text: prog.label.clone().unwrap_or_default(),
            image_ref: String::new(),
        });
    }
    for (idx, row) in rows.iter().enumerate() {
        let row_idx = u32::try_from(idx).unwrap_or(u32::MAX);
        if let Some(cell) = row.cell {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Placement,
                flags: (u32::from(cell.x) << 8) | u32::from(cell.y),
                row: row_idx,
                count: (u32::from(cell.w) << 8) | u32::from(cell.h),
                text: String::new(),
                image_ref: String::new(),
            });
        }
        if row.indent > 0 || row.disclosure != RowDisclosure::None {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::RowHierarchy,
                flags: row.disclosure.as_u32(),
                row: row_idx,
                count: u32::from(row.indent),
                text: String::new(),
                image_ref: String::new(),
            });
        }
        if let Some(visual) = &row.visual {
            encode_row_visual(row_idx, visual, records);
        }
    }
}

fn append_multi_filters(
    filters: &[ListFilter],
    info: &mut BlockLayoutInfo,
    records: &mut Vec<LayoutRecord>,
) {
    for (group_idx, filter) in filters.iter().enumerate() {
        let group = u32::try_from(group_idx).unwrap_or(0);
        info.flags |= LAYOUT_FLAG_HAS_FILTER;
        if filter.style == FilterStyle::Tabs {
            info.flags |= LAYOUT_FLAG_FILTER_TABS;
        }
        if let Some(ph) = filter.placeholder.as_deref() {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::FilterPlaceholder,
                flags: group,
                row: 0,
                count: 0,
                text: ph.to_owned(),
                image_ref: String::new(),
            });
        }
        for opt in &filter.options {
            let selected = u32::from(filter.selected.as_deref() == Some(opt.value.as_str()));
            records.push(LayoutRecord {
                kind: LayoutRecordKind::FilterOption,
                flags: group,
                row: selected,
                count: 0,
                text: opt.title.clone(),
                image_ref: opt.value.clone(),
            });
        }
    }
}

fn encode_row_visual(row: u32, visual: &CheckedRowVisual, records: &mut Vec<LayoutRecord>) {
    match visual {
        CheckedRowVisual::Gauge { .. }
        | CheckedRowVisual::Range { .. }
        | CheckedRowVisual::Compass { .. }
        | CheckedRowVisual::Arc { .. }
        | CheckedRowVisual::Strip { .. } => encode_meter_visual(row, visual, records),
        CheckedRowVisual::Contrast { .. }
        | CheckedRowVisual::Image { .. }
        | CheckedRowVisual::Timeline { .. }
        | CheckedRowVisual::Countdown { .. }
        | CheckedRowVisual::DocumentPage { .. } => encode_media_visual(row, visual, records),
    }
}

fn encode_meter_visual(row: u32, visual: &CheckedRowVisual, records: &mut Vec<LayoutRecord>) {
    match visual {
        CheckedRowVisual::Gauge {
            display,
            label,
            permille,
            angle_decideg,
            scale,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::Gauge,
            flags: tone.as_u32() | (scale.as_u32() << 8),
            row,
            count: (u32::from(*angle_decideg) << 16) | u32::from(*permille),
            text: display.clone(),
            image_ref: label.clone(),
        }),
        CheckedRowVisual::Range {
            start_permille,
            end_permille,
            low_label,
            high_label,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::RangeBar,
            flags: tone.as_u32(),
            row,
            count: (u32::from(*start_permille) << 16) | u32::from(*end_permille),
            text: low_label.clone(),
            image_ref: high_label.clone(),
        }),
        CheckedRowVisual::Compass {
            degrees,
            label,
            sublabel,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::Compass,
            flags: tone.as_u32(),
            row,
            count: u32::from(*degrees),
            text: label.clone(),
            image_ref: sublabel.clone(),
        }),
        CheckedRowVisual::Arc {
            permille,
            label,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::ArcGauge,
            flags: tone.as_u32(),
            row,
            count: u32::from(*permille),
            text: label.clone(),
            image_ref: String::new(),
        }),
        CheckedRowVisual::Strip { items } => {
            for (i, item) in items.iter().enumerate() {
                records.push(LayoutRecord {
                    kind: LayoutRecordKind::Strip,
                    flags: item.tone.as_u32(),
                    row,
                    count: u32::try_from(i).unwrap_or(u32::MAX),
                    text: format!("{}\t{}", item.label, item.value),
                    image_ref: item.icon.clone().unwrap_or_default(),
                });
            }
        }
        _ => {}
    }
}

fn encode_media_visual(row: u32, visual: &CheckedRowVisual, records: &mut Vec<LayoutRecord>) {
    match visual {
        CheckedRowVisual::Contrast {
            foreground,
            background,
            sample,
            ratio_x100,
            pass_flags,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::Contrast,
            flags: *pass_flags,
            row,
            count: *ratio_x100,
            text: format!("{foreground}\t{background}"),
            image_ref: sample.clone(),
        }),
        CheckedRowVisual::Image {
            src,
            checkerboard,
            caption,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::ImagePreview,
            flags: u32::from(*checkerboard),
            row,
            count: 0,
            text: caption.clone(),
            image_ref: src.clone(),
        }),
        CheckedRowVisual::Timeline {
            start_label,
            end_label,
            permille,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::Timeline,
            flags: tone.as_u32(),
            row,
            count: u32::from(*permille),
            text: start_label.clone(),
            image_ref: end_label.clone(),
        }),
        CheckedRowVisual::Countdown {
            target_epoch_ms,
            total_secs,
            label,
            tone,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::Countdown,
            flags: tone.as_u32(),
            row,
            count: *total_secs,
            text: target_epoch_ms.to_string(),
            image_ref: label.clone(),
        }),
        CheckedRowVisual::DocumentPage {
            path,
            page,
            total_pages,
            caption,
        } => records.push(LayoutRecord {
            kind: LayoutRecordKind::DocumentPage,
            flags: *total_pages,
            row,
            count: *page,
            text: caption.clone(),
            image_ref: path.clone(),
        }),
        _ => {}
    }
}
