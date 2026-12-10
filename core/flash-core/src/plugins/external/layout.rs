//! Layout computation for plugin result blocks: grid metadata, row image records, and
//! day-grouped agenda sections with local time formatting.

use std::collections::BTreeMap;

use flash_plugin_protocol::limits::{
    DASHBOARD_DEFAULT_COLUMNS, DASHBOARD_MAX_COLUMNS, DASHBOARD_MIN_COLUMNS, GRID_MAX_COLUMNS,
};
use flash_plugin_protocol::pages::{GridAspect, GridCellStyle, GridFit, Layout, WindowPreset};
use flash_plugin_protocol::rich_ui::{
    EmptyView, ListFilter, Pagination, hex_color_needs_light_ink,
};
use flash_plugin_protocol::row::CheckedRow;
use flash_plugin_protocol::visuals::{BackdropToken, BlockProgress};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::abi_pages::{
    BlockLayoutInfo, LAYOUT_FLAG_CELL_GLYPH, LAYOUT_FLAG_CELL_SWATCH, LAYOUT_FLAG_DYNAMIC_PAGE,
    LAYOUT_FLAG_FIT_FILL, LAYOUT_FLAG_HAS_EMPTY_VIEW, LAYOUT_FLAG_HAS_FILTER, LAYOUT_FLAG_HAS_MORE,
    LAYOUT_FLAG_SPLIT_VIEW, LAYOUT_FLAG_WINDOW_BROWSER, LAYOUT_FLAG_WINDOW_STUDIO,
    LAYOUT_ITEM_ALL_DAY, LAYOUT_ITEM_LIGHT_INK, LAYOUT_ITEM_NOW, LAYOUT_ITEM_PAST, LayoutKind,
    LayoutRecord, LayoutRecordKind,
};
use crate::clock::{MS_PER_DAY, civil_date};

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const WEEKDAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parsed start/end instant or date of an agenda row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgendaTime {
    /// All-day date `(year, month, day)`.
    AllDay(i32, u8, u8),
    /// Timed instant in Unix milliseconds with written UTC offset in seconds.
    Timed {
        /// Epoch milliseconds.
        ms: i64,
        /// Written offset in seconds (used when the local zone is unknown).
        offset_secs: i32,
    },
}

/// Parses an agenda `start` or `end` field (`"YYYY-MM-DD"` or RFC 3339 date-time with offset/`Z`).
#[must_use]
pub fn parse_agenda_time(text: &str) -> Option<AgendaTime> {
    if text.len() == 10 {
        let (y, m, d) = parse_ymd(text)?;
        return Some(AgendaTime::AllDay(y, m, d));
    }
    let ts: Timestamp = text.parse().ok()?;
    let offset_secs = parse_rfc3339_offset_secs(text).unwrap_or(0);
    Some(AgendaTime::Timed {
        ms: ts.as_millisecond(),
        offset_secs,
    })
}

fn parse_ymd(raw: &str) -> Option<(i32, u8, u8)> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = raw[0..4].parse().ok()?;
    let month: u8 = raw[5..7].parse().ok()?;
    let day: u8 = raw[8..10].parse().ok()?;
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some((year, month, day))
}

fn parse_rfc3339_offset_secs(s: &str) -> Option<i32> {
    let rest = s.get(11..)?;
    let tz_pos = rest.find(['Z', 'z', '+', '-'])?;
    let tz = &rest[tz_pos..];
    if tz == "Z" || tz == "z" {
        return Some(0);
    }
    let b = tz.as_bytes();
    if b.len() != 6 || b[3] != b':' {
        return None;
    }
    let sign = if b[0] == b'-' { -1 } else { 1 };
    let h: i32 = tz[1..3].parse().ok()?;
    let m: i32 = tz[4..6].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

/// Optional rich UI metadata accompanying a plugin block (`api >= 1.12`).
#[expect(
    clippy::struct_excessive_bools,
    reason = "feature gates and block mode flags are independent booleans"
)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RichLayoutExtras<'a> {
    /// Selected / available header filter dropdown options.
    pub filter: Option<&'a ListFilter>,
    /// Rich empty view metadata.
    pub empty_view: Option<&'a EmptyView>,
    /// Pagination cursor and `has_more` flag.
    pub pagination: Option<&'a Pagination>,
    /// Optional featured hero row id (`api >= 1.13`).
    pub hero: Option<&'a str>,
    /// Optional responsive window size preset (`default`, `studio`, or `browser`).
    pub window: Option<WindowPreset>,
    /// Optional multi-filter header groups (`api >= 1.14`).
    pub filters: &'a [ListFilter],
    /// Optional semantic backdrop token (`api >= 1.14`).
    pub backdrop: Option<BackdropToken>,
    /// Optional block-level live progress bar (`api >= 1.14`).
    pub progress: Option<&'a BlockProgress>,
    /// True when the reply requests multiline query input (`api >= 1.14`).
    pub multiline: bool,
    /// True when this block belongs to a dynamic `Page::List`.
    pub dynamic_page: bool,
    /// True when `FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI` is enabled.
    pub rich_ui_enabled: bool,
    /// True when `FLASH_CONFIG_FLAG2_PLUGIN_VISUALS` is enabled.
    pub visuals_enabled: bool,
}

/// Builds the [`BlockLayoutInfo`] and optional [`LayoutRecord`]s for a plugin block.
#[must_use]
pub fn build_block_layout(
    layout: &Layout,
    rows: &[CheckedRow],
    now_ms: i64,
    tz: Option<&TimeZone>,
    hour_12: bool,
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    build_block_layout_rich(
        layout,
        rows,
        now_ms,
        tz,
        hour_12,
        RichLayoutExtras::default(),
    )
}

/// Builds [`BlockLayoutInfo`] and [`LayoutRecord`]s including v1.12 rich UI sections, badges,
/// token icons, filter dropdown, empty view, and pagination metadata when enabled.
#[must_use]
pub fn build_block_layout_rich(
    layout: &Layout,
    rows: &[CheckedRow],
    now_ms: i64,
    tz: Option<&TimeZone>,
    hour_12: bool,
    extras: RichLayoutExtras<'_>,
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let (mut info, mut records) = match layout {
        Layout::List { split_view } => {
            let (mut info, recs) = build_list_layout(rows);
            if *split_view && extras.rich_ui_enabled {
                info.flags |= LAYOUT_FLAG_SPLIT_VIEW;
            }
            (info, recs)
        }
        Layout::Grid {
            columns,
            aspect,
            fit,
            cell_style,
        } => build_grid_layout(*columns, *aspect, *fit, *cell_style, rows),
        Layout::Agenda { from, days } => {
            build_agenda_layout(from.as_deref(), *days, rows, now_ms, tz, hour_12)
        }
        Layout::Dashboard { columns } => build_dashboard_layout(*columns, rows),
    };
    if let Some(preset) = extras.window {
        match preset {
            WindowPreset::Default => {}
            WindowPreset::Studio => info.flags |= LAYOUT_FLAG_WINDOW_STUDIO,
            WindowPreset::Browser => info.flags |= LAYOUT_FLAG_WINDOW_BROWSER,
        }
    }
    if extras.rich_ui_enabled {
        append_rich_layout_records(layout, rows, extras, &mut info, &mut records);
    }
    if extras.visuals_enabled {
        super::layout_visuals::append_visual_records(rows, extras, &mut info, &mut records);
    }
    (info, records)
}

fn append_rich_layout_records(
    layout: &Layout,
    rows: &[CheckedRow],
    extras: RichLayoutExtras<'_>,
    info: &mut BlockLayoutInfo,
    records: &mut Vec<LayoutRecord>,
) {
    if extras.dynamic_page {
        info.flags |= LAYOUT_FLAG_DYNAMIC_PAGE;
    }
    // Consecutive row sections for List and Grid (Agenda emits its own day sections).
    if !matches!(layout, Layout::Agenda { .. }) {
        append_row_section_records(rows, records);
    }
    // Per-row badges and token icons.
    append_row_badge_and_icon_records(rows, records);
    // Optional featured hero row (supported on List, Agenda, and Dashboard).
    let hero_idx = if matches!(
        layout,
        Layout::List { .. } | Layout::Agenda { .. } | Layout::Dashboard { .. }
    ) {
        extras
            .hero
            .and_then(|id| rows.iter().position(|r| r.id == id))
    } else {
        None
    };
    if let Some(idx) = hero_idx {
        records.push(LayoutRecord {
            kind: LayoutRecordKind::Hero,
            flags: 0,
            row: u32::try_from(idx).unwrap_or(u32::MAX),
            count: 0,
            text: String::new(),
            image_ref: String::new(),
        });
    }
    // KPI metric and sparkline records (Dashboard rows and the featured hero row only).
    append_metric_and_sparkline_records(
        rows,
        matches!(layout, Layout::Dashboard { .. }),
        hero_idx,
        records,
    );
    if let Some(filter) = extras.filter {
        info.flags |= LAYOUT_FLAG_HAS_FILTER;
        if let Some(ph) = filter.placeholder.as_deref() {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::FilterPlaceholder,
                flags: 0,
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
                flags: 0,
                row: selected,
                count: 0,
                text: opt.title.clone(),
                image_ref: opt.value.clone(),
            });
        }
    }
    if let Some(empty) = extras.empty_view {
        info.flags |= LAYOUT_FLAG_HAS_EMPTY_VIEW;
        let combined = match empty.description.as_deref() {
            Some(desc) => format!("{}\n{desc}", empty.title),
            None => empty.title.clone(),
        };
        records.push(LayoutRecord {
            kind: LayoutRecordKind::EmptyState,
            flags: 0,
            row: 0,
            count: 0,
            text: combined,
            image_ref: empty.icon.clone().unwrap_or_default(),
        });
    }
    if let Some(pg) = extras.pagination {
        if pg.has_more {
            info.flags |= LAYOUT_FLAG_HAS_MORE;
        }
        if let Some(cur) = pg.cursor.as_deref() {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::PaginationCursor,
                flags: 0,
                row: 0,
                count: 0,
                text: cur.to_owned(),
                image_ref: String::new(),
            });
        }
    }
}

fn append_row_section_records(rows: &[CheckedRow], records: &mut Vec<LayoutRecord>) {
    let mut idx = 0usize;
    while idx < rows.len() {
        if let Some(sec) = rows[idx].section.as_deref() {
            let start = idx;
            while idx < rows.len() && rows[idx].section.as_deref() == Some(sec) {
                idx += 1;
            }
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Section,
                flags: 0,
                row: u32::try_from(start).unwrap_or(u32::MAX),
                count: u32::try_from(idx - start).unwrap_or(u32::MAX),
                text: sec.to_owned(),
                image_ref: String::new(),
            });
        } else {
            idx += 1;
        }
    }
}

fn append_row_badge_and_icon_records(rows: &[CheckedRow], records: &mut Vec<LayoutRecord>) {
    for (idx, row) in rows.iter().enumerate() {
        let r = u32::try_from(idx).unwrap_or(u32::MAX);
        if let Some(icon) = row.icon.as_deref() {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::RowIcon,
                flags: 0,
                row: r,
                count: 0,
                text: String::new(),
                image_ref: icon.to_owned(),
            });
        }
        for badge in &row.badges {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Badge,
                flags: badge.tone.as_u32(),
                row: r,
                count: 0,
                text: badge.text.clone(),
                image_ref: badge.icon.clone().unwrap_or_default(),
            });
        }
    }
}

fn append_metric_and_sparkline_records(
    rows: &[CheckedRow],
    is_dashboard: bool,
    hero_idx: Option<usize>,
    records: &mut Vec<LayoutRecord>,
) {
    for (idx, row) in rows.iter().enumerate() {
        let Some(metric) = row.metric.as_ref() else {
            continue;
        };
        if !is_dashboard && hero_idx != Some(idx) {
            continue;
        }
        let r = u32::try_from(idx).unwrap_or(u32::MAX);
        let tone = metric.tone.as_u32();
        records.push(LayoutRecord {
            kind: LayoutRecordKind::Metric,
            flags: tone,
            row: r,
            count: metric.progress_permille.map_or(0, |p| p + 1),
            text: metric.value.clone(),
            image_ref: String::new(),
        });
        if !metric.sparkline.is_empty() {
            let csv = metric
                .sparkline
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(",");
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Sparkline,
                flags: tone,
                row: r,
                count: u32::try_from(metric.sparkline.len()).unwrap_or(u32::MAX),
                text: csv,
                image_ref: String::new(),
            });
        }
    }
}

fn build_dashboard_layout(
    columns: Option<u32>,
    rows: &[CheckedRow],
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let cols = columns
        .filter(|c| (DASHBOARD_MIN_COLUMNS..=DASHBOARD_MAX_COLUMNS).contains(c))
        .unwrap_or(DASHBOARD_DEFAULT_COLUMNS);
    let info = BlockLayoutInfo {
        kind: LayoutKind::Dashboard,
        columns: cols,
        aspect_w: 0,
        aspect_h: 0,
        flags: 0,
    };
    let mut records = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        if let Some(image) = &row.image {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Item,
                flags: 0,
                row: u32::try_from(idx).unwrap_or(u32::MAX),
                count: 0,
                text: String::new(),
                image_ref: image.clone(),
            });
        }
    }
    (info, records)
}

fn build_list_layout(rows: &[CheckedRow]) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let mut records = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        if let Some(image) = &row.image {
            records.push(LayoutRecord {
                kind: LayoutRecordKind::Item,
                flags: 0,
                row: u32::try_from(idx).unwrap_or(u32::MAX),
                count: 0,
                text: String::new(),
                image_ref: image.clone(),
            });
        }
    }
    (BlockLayoutInfo::default(), records)
}

fn build_grid_layout(
    columns: Option<u32>,
    aspect: Option<GridAspect>,
    fit: Option<GridFit>,
    cell_style: GridCellStyle,
    rows: &[CheckedRow],
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let cols = columns
        .filter(|c| (1..=GRID_MAX_COLUMNS).contains(c))
        .unwrap_or(5);
    let (aspect_w, aspect_h) = aspect.unwrap_or_default().ratio();
    let mut flags = match fit.unwrap_or_default() {
        GridFit::Contain => 0,
        GridFit::Fill => LAYOUT_FLAG_FIT_FILL,
    };
    match cell_style {
        GridCellStyle::Image => {}
        GridCellStyle::Swatch => flags |= LAYOUT_FLAG_CELL_SWATCH,
        GridCellStyle::Glyph => flags |= LAYOUT_FLAG_CELL_GLYPH,
    }
    let info = BlockLayoutInfo {
        kind: LayoutKind::Grid,
        columns: cols,
        aspect_w,
        aspect_h,
        flags,
    };
    let mut records = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let r = u32::try_from(idx).unwrap_or(u32::MAX);
        match cell_style {
            GridCellStyle::Image => {
                if let Some(image) = &row.image {
                    records.push(LayoutRecord {
                        kind: LayoutRecordKind::Item,
                        flags: 0,
                        row: r,
                        count: 0,
                        text: String::new(),
                        image_ref: image.clone(),
                    });
                }
            }
            GridCellStyle::Swatch => {
                if let Some(hex) = &row.color {
                    let item_flags = if hex_color_needs_light_ink(hex) {
                        LAYOUT_ITEM_LIGHT_INK
                    } else {
                        0
                    };
                    records.push(LayoutRecord {
                        kind: LayoutRecordKind::Item,
                        flags: item_flags,
                        row: r,
                        count: 0,
                        text: String::new(),
                        image_ref: hex.clone(),
                    });
                }
            }
            GridCellStyle::Glyph => {
                if let Some(glyph) = &row.glyph {
                    records.push(LayoutRecord {
                        kind: LayoutRecordKind::Item,
                        flags: 0,
                        row: r,
                        count: 0,
                        text: glyph.clone(),
                        image_ref: String::new(),
                    });
                }
            }
        }
    }
    (info, records)
}

struct SortedAgendaItem {
    not_all_day: bool,
    sort_ms: i64,
    orig_idx: u32,
    rec: LayoutRecord,
}

fn seed_agenda_days(
    from: Option<&str>,
    days: Option<u32>,
    sections: &mut BTreeMap<(i32, u8, u8), Vec<SortedAgendaItem>>,
) {
    let Some(from_str) = from else { return };
    let Some((y, m, d)) = parse_ymd(from_str) else {
        return;
    };
    let span = days.filter(|n| (1..=14).contains(n)).unwrap_or(7);
    let Ok(mut cur) = Date::new(
        i16::try_from(y).unwrap_or(2026),
        i8::try_from(m).unwrap_or(1),
        i8::try_from(d).unwrap_or(1),
    ) else {
        return;
    };
    for _ in 0..span {
        sections
            .entry((
                i32::from(cur.year()),
                u8::try_from(cur.month()).unwrap_or(1),
                u8::try_from(cur.day()).unwrap_or(1),
            ))
            .or_default();
        let Ok(next) = cur.tomorrow() else { break };
        cur = next;
    }
}

fn build_agenda_layout(
    from: Option<&str>,
    days: Option<u32>,
    rows: &[CheckedRow],
    now_ms: i64,
    tz: Option<&TimeZone>,
    hour_12: bool,
) -> (BlockLayoutInfo, Vec<LayoutRecord>) {
    let info = BlockLayoutInfo {
        kind: LayoutKind::Agenda,
        columns: 0,
        aspect_w: 0,
        aspect_h: 0,
        flags: 0,
    };
    let today = tz.and_then(|z| date_in_tz(now_ms, z));
    let mut sections: BTreeMap<(i32, u8, u8), Vec<SortedAgendaItem>> = BTreeMap::new();
    seed_agenda_days(from, days, &mut sections);

    for (idx, row) in rows.iter().enumerate() {
        let Some(start_str) = row.start.as_deref() else {
            continue;
        };
        let Some(start) = parse_agenda_time(start_str) else {
            continue;
        };
        let end = row
            .end
            .as_deref()
            .and_then(parse_agenda_time)
            .filter(|e| end_matches_start(&start, e));

        let (date_key, time_text, flags) = format_agenda_item(
            &start,
            end.as_ref(),
            row.all_day,
            now_ms,
            today,
            tz,
            hour_12,
        );
        let row_idx = u32::try_from(idx).unwrap_or(u32::MAX);
        let is_all_day = (flags & LAYOUT_ITEM_ALL_DAY) != 0;
        let sort_ms = match start {
            AgendaTime::AllDay(..) => i64::MIN,
            AgendaTime::Timed { ms, .. } => ms,
        };
        let rec = LayoutRecord {
            kind: LayoutRecordKind::Item,
            flags,
            row: row_idx,
            count: 0,
            text: time_text,
            image_ref: row.image.clone().unwrap_or_default(),
        };
        sections
            .entry(date_key)
            .or_default()
            .push(SortedAgendaItem {
                not_all_day: !is_all_day,
                sort_ms,
                orig_idx: row_idx,
                rec,
            });
    }

    let mut section_records = Vec::with_capacity(sections.len());
    let mut item_records = Vec::new();
    for (date, mut items) in sections {
        items.sort_by_key(|item| (item.not_all_day, item.sort_ms, item.orig_idx));
        let title = format_section_title(date, today);
        let first_row = items.first().map_or(0, |item| item.orig_idx);
        let count = u32::try_from(items.len()).unwrap_or(0);
        section_records.push(LayoutRecord {
            kind: LayoutRecordKind::Section,
            flags: 0,
            row: first_row,
            count,
            text: title,
            image_ref: if count == 0 {
                "No events".to_owned()
            } else {
                String::new()
            },
        });
        item_records.extend(items.into_iter().map(|item| item.rec));
    }
    section_records.extend(item_records);
    (info, section_records)
}

fn end_matches_start(start: &AgendaTime, end: &AgendaTime) -> bool {
    match (start, end) {
        (AgendaTime::AllDay(sy, sm, sd), AgendaTime::AllDay(ey, em, ed)) => {
            (ey, em, ed) >= (sy, sm, sd)
        }
        (AgendaTime::Timed { ms: s, .. }, AgendaTime::Timed { ms: e, .. }) => e >= s,
        _ => false,
    }
}

fn format_agenda_item(
    start: &AgendaTime,
    end: Option<&AgendaTime>,
    all_day_flag: bool,
    now_ms: i64,
    today: Option<(i32, u8, u8)>,
    tz: Option<&TimeZone>,
    hour_12: bool,
) -> ((i32, u8, u8), String, u32) {
    match start {
        AgendaTime::AllDay(y, m, d) => ((*y, *m, *d), "All day".to_owned(), LAYOUT_ITEM_ALL_DAY),
        AgendaTime::Timed { ms, offset_secs } => {
            let (date, sh, sm) = local_parts(*ms, *offset_secs, tz);
            if all_day_flag {
                return (date, "All day".to_owned(), LAYOUT_ITEM_ALL_DAY);
            }
            let mut flags = 0;
            let end_ms = match end {
                Some(AgendaTime::Timed { ms: ems, .. }) => Some(*ems),
                _ => None,
            };
            if let Some(ems) = end_ms {
                if *ms <= now_ms && now_ms < ems {
                    flags |= LAYOUT_ITEM_NOW;
                } else if today == Some(date) && ems <= now_ms {
                    flags |= LAYOUT_ITEM_PAST;
                }
            } else if today == Some(date) && *ms <= now_ms {
                flags |= LAYOUT_ITEM_PAST;
            }
            let start_txt = format_hm(sh, sm, hour_12);
            let text = match end {
                Some(AgendaTime::Timed {
                    ms: ems,
                    offset_secs: eoff,
                }) => {
                    let (edate, eh, em) = local_parts(*ems, *eoff, tz);
                    if edate == date {
                        format!("{start_txt} \u{2013} {}", format_hm(eh, em, hour_12))
                    } else {
                        format!("{start_txt} \u{2013} {}", format_short_date(edate))
                    }
                }
                _ => start_txt,
            };
            (date, text, flags)
        }
    }
}

fn date_in_tz(ms: i64, tz: &TimeZone) -> Option<(i32, u8, u8)> {
    let ts = Timestamp::from_millisecond(ms).ok()?;
    let dt = tz.to_datetime(ts);
    Some((
        i32::from(dt.year()),
        u8::try_from(dt.month()).ok()?,
        u8::try_from(dt.day()).ok()?,
    ))
}

fn local_parts(ms: i64, offset_secs: i32, tz: Option<&TimeZone>) -> ((i32, u8, u8), u8, u8) {
    if let Some(z) = tz
        && let Ok(ts) = Timestamp::from_millisecond(ms)
    {
        let dt = z.to_datetime(ts);
        return (
            (
                i32::from(dt.year()),
                u8::try_from(dt.month()).unwrap_or(1),
                u8::try_from(dt.day()).unwrap_or(1),
            ),
            u8::try_from(dt.hour()).unwrap_or(0),
            u8::try_from(dt.minute()).unwrap_or(0),
        );
    }
    let shifted = ms.saturating_add(i64::from(offset_secs) * 1000);
    let cd = civil_date(shifted);
    let rem = shifted.rem_euclid(MS_PER_DAY);
    let mins = rem / 60_000;
    let h = u8::try_from(mins / 60).unwrap_or(0);
    let m = u8::try_from(mins % 60).unwrap_or(0);
    (
        (
            cd.year,
            u8::try_from(cd.month).unwrap_or(1),
            u8::try_from(cd.day).unwrap_or(1),
        ),
        h,
        m,
    )
}

fn format_hm(hour: u8, minute: u8, hour_12: bool) -> String {
    if !hour_12 {
        return format!("{hour:02}:{minute:02}");
    }
    let suffix = if hour >= 12 { "PM" } else { "AM" };
    let h12 = match hour % 12 {
        0 => 12,
        v => v,
    };
    format!("{h12}:{minute:02} {suffix}")
}

fn format_section_title(date: (i32, u8, u8), today: Option<(i32, u8, u8)>) -> String {
    if let Some(t) = today {
        if date == t {
            return "Today".to_owned();
        }
        if let Ok(td) = Date::new(
            i16::try_from(t.0).unwrap_or(2026),
            i8::try_from(t.1).unwrap_or(1),
            i8::try_from(t.2).unwrap_or(1),
        ) {
            if let Ok(tmrw) = td.tomorrow()
                && (
                    i32::from(tmrw.year()),
                    u8::try_from(tmrw.month()).unwrap_or(1),
                    u8::try_from(tmrw.day()).unwrap_or(1),
                ) == date
            {
                return "Tomorrow".to_owned();
            }
            if let Ok(yest) = td.yesterday()
                && (
                    i32::from(yest.year()),
                    u8::try_from(yest.month()).unwrap_or(1),
                    u8::try_from(yest.day()).unwrap_or(1),
                ) == date
            {
                return "Yesterday".to_owned();
            }
        }
    }
    let weekday = weekday_index(date);
    let month = MONTHS
        .get(usize::from(date.1.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    let wd = WEEKDAYS.get(weekday).copied().unwrap_or("");
    if today.is_some_and(|t| t.0 != date.0) {
        format!("{wd} {} {month} {}", date.2, date.0)
    } else {
        format!("{wd} {} {month}", date.2)
    }
}

fn format_short_date(date: (i32, u8, u8)) -> String {
    let wd = WEEKDAYS_SHORT
        .get(weekday_index(date))
        .copied()
        .unwrap_or("");
    let mon = MONTHS_SHORT
        .get(usize::from(date.1.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    format!("{wd} {} {mon}", date.2)
}

fn weekday_index(date: (i32, u8, u8)) -> usize {
    Date::new(
        i16::try_from(date.0).unwrap_or(2026),
        i8::try_from(date.1).unwrap_or(1),
        i8::try_from(date.2).unwrap_or(1),
    )
    .map_or(0, |d| {
        usize::from(d.weekday().to_monday_zero_offset().unsigned_abs())
    })
}
