//! Now Playing Media Controller view (`MediaControllerSurfaceView.swift` / `SurfaceCraftMetrics`).
//! Displays cover art, track info, seekable scrubber, transport buttons, and player switcher.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, ContentFit, Image, Label, Orientation, Overflow, Overlay,
    Picture, PolicyType, Scale, ScrolledWindow,
};

use super::artwork;
use super::lyrics::{self, LyricsResult, SyncedLyricLine};
use super::mpris::{MediaAction, MprisTrack};

/// `SurfaceCraftMetrics.mediaArtworkSize` = 152 pt.
const ARTWORK_SIZE: i32 = 152;
/// `SurfaceCraftMetrics.mediaPlayButtonSize` = 46 pt.
const PLAY_BTN_SIZE: i32 = 46;
/// `SurfaceCraftMetrics.mediaStepButtonSize` = 36 pt.
const STEP_BTN_SIZE: i32 = 36;
/// Local clock tick while visible and playing (zero timer when hidden or paused).
const CLOCK_TICK_MS: u64 = 500;

type MediaActionCb = Rc<RefCell<Option<Box<dyn Fn(String, MediaAction)>>>>;

/// Reusable GTK4 Media Controller card for `Scope::NowPlaying` and preview captures.
pub struct MediaControllerView {
    pub root: Overlay,
    backdrop_pic: Picture,
    eyebrow: Label,
    status_dot: GtkBox,
    player_switcher: GtkBox,
    lyrics_toggle_btn: Button,
    lyrics_divider: GtkBox,
    lyrics_pane: GtkBox,
    lyrics_badge: Label,
    lyrics_stack: GtkBox,
    artwork_img: Image,
    artwork_placeholder: Label,
    title_lbl: Label,
    subtitle_lbl: Label,
    elapsed_lbl: Label,
    duration_lbl: Label,
    scrubber: Scale,
    prev_btn: Button,
    play_btn: Button,
    next_btn: Button,
    tracks: Rc<RefCell<Vec<MprisTrack>>>,
    selected_idx: Rc<Cell<usize>>,
    suppress_seek: Rc<Cell<bool>>,
    art_gen: Rc<Cell<u64>>,
    lyrics_gen: Rc<Cell<u64>>,
    synced_lines: Rc<RefCell<Vec<SyncedLyricLine>>>,
    synced_btns: Rc<RefCell<Vec<Button>>>,
    active_lyric_idx: Rc<Cell<Option<usize>>>,
    anchor_pos_us: Rc<Cell<i64>>,
    anchor_time: Rc<RefCell<Instant>>,
    duration_us: Rc<Cell<i64>>,
    is_playing: Rc<Cell<bool>>,
    timer_id: Rc<RefCell<Option<glib::SourceId>>>,
    data_dir: Rc<RefCell<Option<PathBuf>>>,
    on_action: MediaActionCb,
}

impl MediaControllerView {
    pub fn new(on_action: impl Fn(String, MediaAction) + 'static) -> Self {
        let root = Overlay::builder()
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .overflow(Overflow::Hidden)
            .visible(false)
            .build();

        let backdrop_pic = Picture::builder()
            .content_fit(ContentFit::Cover)
            .can_shrink(true)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-media-backdrop"])
            .build();
        let scrim = GtkBox::builder()
            .hexpand(true)
            .vexpand(true)
            .css_classes(["flash-media-scrim"])
            .build();
        root.set_child(Some(&backdrop_pic));
        root.add_overlay(&scrim);

        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12) // SurfaceCraftMetrics.mediaSectionGap (12 pt)
            .hexpand(true)
            .vexpand(true)
            .halign(Align::Fill)
            .valign(Align::Fill)
            .css_classes(["flash-media-root"])
            .build();
        root.add_overlay(&content);

        let top_bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let status_dot = GtkBox::builder()
            .width_request(7) // SurfaceCraftMetrics.mediaStatusDotSize (7 pt)
            .height_request(7)
            .valign(Align::Center)
            .css_classes(["flash-media-dot"])
            .build();
        let eyebrow = Label::builder()
            .label("NOW PLAYING")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["flash-media-eyebrow"])
            .build();
        let player_switcher = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .valign(Align::Center)
            .build();
        let lyrics_toggle_btn = Button::builder()
            .label("Lyrics")
            .tooltip_text("Toggle lyrics fetched from lrclib.net (HTTPS)")
            .can_focus(false)
            .css_classes(["flash-media-pill"])
            .build();
        top_bar.append(&status_dot);
        top_bar.append(&eyebrow);
        top_bar.append(&player_switcher);
        top_bar.append(&lyrics_toggle_btn);

        let split = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(16)
            .vexpand(true)
            .hexpand(true)
            .build();

        let stage = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(22) // SurfaceCraftMetrics.mediaPadH (22 pt)
            .vexpand(true)
            .hexpand(true)
            .valign(Align::Center)
            .halign(Align::Fill)
            .build();

        // Right lyrics pane (hidden until user enables lrclib.net opt-in).
        let lyrics_divider = GtkBox::builder()
            .vexpand(true)
            .css_classes(["flash-media-divider"])
            .build();
        let lyrics_pane = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .width_request(260)
            .vexpand(true)
            .visible(false)
            .build();
        let lyrics_head = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .valign(Align::Center)
            .build();
        lyrics_head.append(
            &Label::builder()
                .label("LYRICS")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["flash-media-eyebrow"])
                .build(),
        );
        let lyrics_badge = Label::builder()
            .label("OFF")
            .css_classes(["flash-media-lyrics-badge"])
            .build();
        lyrics_head.append(&lyrics_badge);
        let lyrics_stack = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .build();
        let lyrics_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .vexpand(true)
            .child(&lyrics_stack)
            .build();
        lyrics_pane.append(&lyrics_head);
        lyrics_pane.append(&lyrics_scroll);

        // Artwork square
        let art_frame = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .width_request(ARTWORK_SIZE)
            .height_request(ARTWORK_SIZE)
            .halign(Align::Center)
            .valign(Align::Center)
            .overflow(Overflow::Hidden)
            .css_classes(["flash-media-artwork"])
            .build();
        let artwork_img = Image::builder()
            .pixel_size(ARTWORK_SIZE)
            .width_request(ARTWORK_SIZE)
            .height_request(ARTWORK_SIZE)
            .visible(false)
            .build();
        let artwork_placeholder = Label::builder()
            .label("\u{266B}")
            .halign(Align::Center)
            .valign(Align::Center)
            .vexpand(true)
            .css_classes(["flash-media-art-placeholder"])
            .build();
        art_frame.append(&artwork_img);
        art_frame.append(&artwork_placeholder);

        // Right metadata + scrubber + transport
        let info_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12) // SurfaceCraftMetrics.mediaSectionGap (12 pt)
            .hexpand(true)
            .valign(Align::Center)
            .build();

        let text_col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .build();
        let title_lbl = Label::builder()
            .label("Nothing playing")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-media-title"])
            .build();
        let subtitle_lbl = Label::builder()
            .label("Start playback in any MPRIS2 player")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["flash-media-subtitle"])
            .build();
        text_col.append(&title_lbl);
        text_col.append(&subtitle_lbl);

        let scrubber_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .valign(Align::Center)
            .build();
        let elapsed_lbl = Label::builder()
            .label("0:00")
            .width_chars(5)
            .xalign(0.0)
            .css_classes(["flash-media-time"])
            .build();
        let scrubber = Scale::with_range(Orientation::Horizontal, 0.0, 1.0, 0.005);
        scrubber.set_hexpand(true);
        scrubber.set_draw_value(false);
        scrubber.add_css_class("flash-media-scrubber");
        let duration_lbl = Label::builder()
            .label("0:00")
            .width_chars(5)
            .xalign(1.0)
            .css_classes(["flash-media-time"])
            .build();
        scrubber_row.append(&elapsed_lbl);
        scrubber_row.append(&scrubber);
        scrubber_row.append(&duration_lbl);

        let transport = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(16) // SurfaceCraftMetrics.mediaTransportGap (16 pt)
            .halign(Align::Start)
            .valign(Align::Center)
            .build();
        let prev_btn = Button::builder()
            .label("\u{23EE}")
            .width_request(STEP_BTN_SIZE)
            .height_request(STEP_BTN_SIZE)
            .can_focus(false)
            .css_classes(["flash-media-step-btn"])
            .build();
        let play_btn = Button::builder()
            .label("\u{25B6}")
            .width_request(PLAY_BTN_SIZE)
            .height_request(PLAY_BTN_SIZE)
            .can_focus(false)
            .css_classes(["flash-media-play-btn"])
            .build();
        let next_btn = Button::builder()
            .label("\u{23ED}")
            .width_request(STEP_BTN_SIZE)
            .height_request(STEP_BTN_SIZE)
            .can_focus(false)
            .css_classes(["flash-media-step-btn"])
            .build();
        transport.append(&prev_btn);
        transport.append(&play_btn);
        transport.append(&next_btn);

        info_col.append(&text_col);
        info_col.append(&scrubber_row);
        info_col.append(&transport);

        stage.append(&art_frame);
        stage.append(&info_col);

        split.append(&stage);
        split.append(&lyrics_divider);
        split.append(&lyrics_pane);

        content.append(&top_bar);
        content.append(&split);

        let tracks = Rc::new(RefCell::new(Vec::<MprisTrack>::new()));
        let selected_idx = Rc::new(Cell::new(0usize));
        let suppress_seek = Rc::new(Cell::new(false));
        let art_gen = Rc::new(Cell::new(0u64));
        let lyrics_gen = Rc::new(Cell::new(0u64));
        let synced_lines = Rc::new(RefCell::new(Vec::<SyncedLyricLine>::new()));
        let synced_btns = Rc::new(RefCell::new(Vec::<Button>::new()));
        let active_lyric_idx = Rc::new(Cell::new(None));
        let anchor_pos_us = Rc::new(Cell::new(0i64));
        let anchor_time = Rc::new(RefCell::new(Instant::now()));
        let duration_us = Rc::new(Cell::new(0i64));
        let is_playing = Rc::new(Cell::new(false));
        let timer_id = Rc::new(RefCell::new(None));
        let data_dir: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let on_action_slot: MediaActionCb = Rc::new(RefCell::new(Some(Box::new(on_action))));

        {
            let dir_slot = data_dir.clone();
            let toggle_btn = lyrics_toggle_btn.clone();
            let pane = lyrics_pane.clone();
            let div = lyrics_divider.clone();
            lyrics_toggle_btn.connect_clicked(move |_| {
                let Some(dir) = dir_slot.borrow().clone() else {
                    return;
                };
                let next = !lyrics::is_lyrics_enabled(&dir);
                if let Err(err) = lyrics::set_lyrics_enabled(&dir, next) {
                    crate::panel::show_status_from_worker(err);
                    return;
                }
                if next {
                    toggle_btn.add_css_class("active");
                } else {
                    toggle_btn.remove_css_class("active");
                }
                pane.set_visible(next);
                div.set_visible(next);
                crate::panel::with_app_state(|st| {
                    st.media_view.render_selected();
                });
            });
        }
        lyrics_divider.set_visible(false);

        // Wire buttons
        {
            let tracks = tracks.clone();
            let sel = selected_idx.clone();
            let cb = on_action_slot.clone();
            prev_btn.connect_clicked(move |_| {
                let tok = tracks.borrow().get(sel.get()).map(|t| t.token.clone());
                if let (Some(tok), Some(f)) = (tok, cb.borrow().as_ref()) {
                    f(tok, MediaAction::Previous);
                }
            });
        }
        {
            let tracks = tracks.clone();
            let sel = selected_idx.clone();
            let cb = on_action_slot.clone();
            play_btn.connect_clicked(move |_| {
                let tok = tracks.borrow().get(sel.get()).map(|t| t.token.clone());
                if let (Some(tok), Some(f)) = (tok, cb.borrow().as_ref()) {
                    f(tok, MediaAction::PlayPause);
                }
            });
        }
        {
            let tracks = tracks.clone();
            let sel = selected_idx.clone();
            let cb = on_action_slot.clone();
            next_btn.connect_clicked(move |_| {
                let tok = tracks.borrow().get(sel.get()).map(|t| t.token.clone());
                if let (Some(tok), Some(f)) = (tok, cb.borrow().as_ref()) {
                    f(tok, MediaAction::Next);
                }
            });
        }
        {
            let tracks = tracks.clone();
            let sel = selected_idx.clone();
            let suppress = suppress_seek.clone();
            let dur = duration_us.clone();
            let cb = on_action_slot.clone();
            scrubber.connect_value_changed(move |s| {
                if suppress.get() {
                    return;
                }
                let d = dur.get();
                if d <= 0 {
                    return;
                }
                let target_us = (s.value().clamp(0.0, 1.0) * d as f64).round() as i64;
                let tok = tracks
                    .borrow()
                    .get(sel.get())
                    .filter(|t| t.can_seek)
                    .map(|t| t.token.clone());
                if let (Some(tok), Some(f)) = (tok, cb.borrow().as_ref()) {
                    f(tok, MediaAction::SeekToUs(target_us));
                }
            });
        }

        Self {
            root,
            backdrop_pic,
            eyebrow,
            status_dot,
            player_switcher,
            lyrics_toggle_btn,
            lyrics_divider,
            lyrics_pane,
            lyrics_badge,
            lyrics_stack,
            artwork_img,
            artwork_placeholder,
            title_lbl,
            subtitle_lbl,
            elapsed_lbl,
            duration_lbl,
            scrubber,
            prev_btn,
            play_btn,
            next_btn,
            tracks,
            selected_idx,
            suppress_seek,
            art_gen,
            lyrics_gen,
            synced_lines,
            synced_btns,
            active_lyric_idx,
            anchor_pos_us,
            anchor_time,
            duration_us,
            is_playing,
            timer_id,
            data_dir,
            on_action: on_action_slot,
        }
    }

    /// Supplies the Flash data directory so the opt-in lyrics toggle persists in `media.json`.
    pub fn set_data_dir(&self, dir: PathBuf) {
        let on = lyrics::is_lyrics_enabled(&dir);
        if on {
            self.lyrics_toggle_btn.add_css_class("active");
        } else {
            self.lyrics_toggle_btn.remove_css_class("active");
        }
        self.lyrics_pane.set_visible(on);
        self.lyrics_divider.set_visible(on);
        *self.data_dir.borrow_mut() = Some(dir);
    }

    pub fn set_visible(&self, visible: bool) {
        self.root.set_visible(visible);
        if visible {
            self.sync_clock_timer();
        } else {
            self.stop_clock_timer();
        }
    }

    pub fn update(&self, new_tracks: Vec<MprisTrack>) {
        let prev_token = self
            .tracks
            .borrow()
            .get(self.selected_idx.get())
            .map(|t| t.token.clone());
        let new_sel = prev_token
            .and_then(|tok| new_tracks.iter().position(|t| t.token == tok))
            .unwrap_or(0);
        *self.tracks.borrow_mut() = new_tracks;
        self.selected_idx.set(new_sel);
        self.rebuild_switcher();
        self.render_selected();
    }

    pub fn seed_demo(&self) {
        self.update(vec![MprisTrack {
            token: "demo".to_owned(),
            bus_name: "org.mpris.MediaPlayer2.demo".to_owned(),
            track_id: None,
            title: "Midnight Signal".to_owned(),
            artist: "Harbor Station".to_owned(),
            album: "Analog Weather".to_owned(),
            app_name: "Music Player".to_owned(),
            icon_key: String::new(),
            art_url: None,
            playing: true,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            can_raise: false,
            duration_us: Some(245_000_000),
            position_us: Some(92_000_000),
        }]);
        self.stop_clock_timer();
    }

    pub fn apply_artwork(&self, generation: u64, bytes: Option<Vec<u8>>) {
        if self.art_gen.get() != generation {
            return;
        }
        if let Some(b) = bytes
            && let Some(tex) = artwork::texture_from_bytes(&b)
        {
            self.artwork_img.set_paintable(Some(&tex));
            self.artwork_img.set_visible(true);
            self.artwork_placeholder.set_visible(false);
            if let Some(blurred) = lyrics::build_blurred_backdrop(&tex) {
                self.backdrop_pic.set_paintable(Some(&blurred));
            }
        } else {
            self.artwork_img.set_visible(false);
            self.artwork_placeholder.set_visible(true);
            self.backdrop_pic
                .set_paintable(Option::<&gtk4::gdk::Paintable>::None);
        }
    }

    pub fn apply_lyrics(&self, generation: u64, result: LyricsResult, fallback_info: String) {
        if self.lyrics_gen.get() != generation {
            return;
        }
        while let Some(c) = self.lyrics_stack.first_child() {
            self.lyrics_stack.remove(&c);
        }
        self.synced_lines.borrow_mut().clear();
        self.synced_btns.borrow_mut().clear();
        self.active_lyric_idx.set(None);

        match result {
            LyricsResult::Synced(lines) => {
                self.lyrics_badge.set_text("SYNCED");
                for line in &lines {
                    let btn = Button::builder()
                        .label(&line.text)
                        .halign(Align::Start)
                        .can_focus(false)
                        .css_classes(["flash-media-lyric-line"])
                        .build();
                    let target_us = (line.time_secs * 1_000_000.0).round() as i64;
                    let tracks = self.tracks.clone();
                    let sel = self.selected_idx.clone();
                    let cb = self.on_action.clone();
                    btn.connect_clicked(move |_| {
                        let tok = tracks
                            .borrow()
                            .get(sel.get())
                            .filter(|t| t.can_seek)
                            .map(|t| t.token.clone());
                        if let (Some(tok), Some(f)) = (tok, cb.borrow().as_ref()) {
                            f(tok, MediaAction::SeekToUs(target_us));
                        }
                    });
                    self.lyrics_stack.append(&btn);
                    self.synced_btns.borrow_mut().push(btn);
                }
                *self.synced_lines.borrow_mut() = lines;
                self.update_synced_highlight();
            }
            LyricsResult::Plain(text) => {
                self.lyrics_badge.set_text("PLAIN");
                self.lyrics_stack.append(
                    &Label::builder()
                        .label(text)
                        .xalign(0.0)
                        .wrap(true)
                        .selectable(true)
                        .css_classes(["flash-media-lyrics-plain"])
                        .build(),
                );
            }
            LyricsResult::Instrumental => {
                self.lyrics_badge.set_text("INSTRUMENTAL");
                self.lyrics_stack.append(
                    &Label::builder()
                        .label("Instrumental track — no vocals.")
                        .xalign(0.0)
                        .wrap(true)
                        .css_classes(["flash-media-lyrics-plain"])
                        .build(),
                );
            }
            LyricsResult::Unavailable => {
                self.lyrics_badge.set_text("INFO");
                self.lyrics_stack.append(
                    &Label::builder()
                        .label(fallback_info)
                        .xalign(0.0)
                        .wrap(true)
                        .css_classes(["flash-media-lyrics-plain"])
                        .build(),
                );
            }
        }
    }

    fn update_synced_highlight(&self) {
        let lines = self.synced_lines.borrow();
        if lines.is_empty() {
            return;
        }
        let extra = if self.is_playing.get() {
            self.anchor_time.borrow().elapsed().as_micros() as i64
        } else {
            0
        };
        let pos_s = self.anchor_pos_us.get().saturating_add(extra) as f64 / 1_000_000.0;
        let Some(idx) = lyrics::active_line_index(&lines, pos_s) else {
            return;
        };
        if self.active_lyric_idx.get() == Some(idx) {
            return;
        }
        let btns = self.synced_btns.borrow();
        if let Some(prev) = self.active_lyric_idx.get()
            && let Some(b) = btns.get(prev)
        {
            b.remove_css_class("active");
        }
        if let Some(b) = btns.get(idx) {
            b.add_css_class("active");
        }
        self.active_lyric_idx.set(Some(idx));
    }

    pub fn stop_clock_timer(&self) {
        if let Some(id) = self.timer_id.borrow_mut().take() {
            id.remove();
        }
    }

    fn rebuild_switcher(&self) {
        while let Some(c) = self.player_switcher.first_child() {
            self.player_switcher.remove(&c);
        }
        let list = self.tracks.borrow();
        if list.len() <= 1 {
            return;
        }
        let cur = self.selected_idx.get();
        for (idx, t) in list.iter().enumerate() {
            let btn = Button::builder()
                .label(&t.app_name)
                .can_focus(false)
                .css_classes(if idx == cur {
                    vec!["flash-media-pill", "active"]
                } else {
                    vec!["flash-media-pill"]
                })
                .build();
            let sel = self.selected_idx.clone();
            let switcher = self.player_switcher.clone();
            let tracks = self.tracks.clone();
            let on_action = self.on_action.clone();
            let eye = self.eyebrow.clone();
            let dot = self.status_dot.clone();
            let title_lbl = self.title_lbl.clone();
            let sub_lbl = self.subtitle_lbl.clone();
            let play_btn = self.play_btn.clone();
            let prev_btn = self.prev_btn.clone();
            let next_btn = self.next_btn.clone();
            let scrubber = self.scrubber.clone();
            let elapsed_lbl = self.elapsed_lbl.clone();
            let duration_lbl = self.duration_lbl.clone();
            let suppress = self.suppress_seek.clone();
            let dur_ref = self.duration_us.clone();
            let anchor_pos = self.anchor_pos_us.clone();
            let anchor_time = self.anchor_time.clone();
            let playing_ref = self.is_playing.clone();
            let img = self.artwork_img.clone();
            let ph = self.artwork_placeholder.clone();
            let art_gen = self.art_gen.clone();
            let _ = on_action;
            btn.connect_clicked(move |_| {
                sel.set(idx);
                let mut child = switcher.first_child();
                let mut i = 0;
                while let Some(c) = child {
                    if i == idx {
                        c.add_css_class("active");
                    } else {
                        c.remove_css_class("active");
                    }
                    child = c.next_sibling();
                    i += 1;
                }
                if let Some(t) = tracks.borrow().get(idx).cloned() {
                    apply_track_to_widgets(
                        &t,
                        &eye,
                        &dot,
                        &title_lbl,
                        &sub_lbl,
                        &play_btn,
                        &prev_btn,
                        &next_btn,
                        &scrubber,
                        &elapsed_lbl,
                        &duration_lbl,
                        &suppress,
                        &dur_ref,
                        &anchor_pos,
                        &anchor_time,
                        &playing_ref,
                        &img,
                        &ph,
                        &art_gen,
                    );
                }
            });
            self.player_switcher.append(&btn);
        }
    }

    fn render_selected(&self) {
        let track = self.tracks.borrow().get(self.selected_idx.get()).cloned();
        let Some(t) = track else {
            self.eyebrow.set_text("NOW PLAYING");
            self.status_dot.remove_css_class("playing");
            self.title_lbl.set_text("Nothing playing");
            self.subtitle_lbl
                .set_text("Start playback in any MPRIS2 player");
            self.play_btn.set_label("\u{25B6}");
            self.prev_btn.set_sensitive(false);
            self.play_btn.set_sensitive(false);
            self.next_btn.set_sensitive(false);
            self.scrubber.set_sensitive(false);
            self.suppress_seek.set(true);
            self.scrubber.set_value(0.0);
            self.suppress_seek.set(false);
            self.elapsed_lbl.set_text("0:00");
            self.duration_lbl.set_text("0:00");
            self.is_playing.set(false);
            self.duration_us.set(0);
            self.artwork_img.set_visible(false);
            self.artwork_placeholder.set_visible(true);
            self.backdrop_pic
                .set_paintable(Option::<&gtk4::gdk::Paintable>::None);
            self.stop_clock_timer();
            return;
        };

        apply_track_to_widgets(
            &t,
            &self.eyebrow,
            &self.status_dot,
            &self.title_lbl,
            &self.subtitle_lbl,
            &self.play_btn,
            &self.prev_btn,
            &self.next_btn,
            &self.scrubber,
            &self.elapsed_lbl,
            &self.duration_lbl,
            &self.suppress_seek,
            &self.duration_us,
            &self.anchor_pos_us,
            &self.anchor_time,
            &self.is_playing,
            &self.artwork_img,
            &self.artwork_placeholder,
            &self.art_gen,
        );
        self.trigger_lyrics_if_enabled(&t);
        self.sync_clock_timer();
    }

    fn trigger_lyrics_if_enabled(&self, t: &MprisTrack) {
        let enabled = self
            .data_dir
            .borrow()
            .as_deref()
            .is_some_and(lyrics::is_lyrics_enabled);
        self.lyrics_pane.set_visible(enabled);
        self.lyrics_divider.set_visible(enabled);
        if !enabled {
            self.lyrics_badge.set_text("OFF");
            return;
        }
        let generation = self.lyrics_gen.get().wrapping_add(1);
        self.lyrics_gen.set(generation);
        self.lyrics_badge.set_text("LOADING");
        let dur_s = t.duration_us.map(|u| u as f64 / 1_000_000.0);
        let fallback = format!(
            "No lyrics found for this track.\n\nArtist: {}\nAlbum: {}\nDuration: {}\nSource: {}",
            if t.artist.is_empty() {
                "\u{2014}"
            } else {
                &t.artist
            },
            if t.album.is_empty() {
                "\u{2014}"
            } else {
                &t.album
            },
            t.duration_us.map_or("\u{2014}".to_owned(), format_clock_us),
            t.app_name
        );
        let (title, artist, album) = (t.title.clone(), t.artist.clone(), t.album.clone());
        crate::panel::spawn_worker("flash-media-lyrics", move || {
            let result = lyrics::fetch_lyrics(&title, &artist, &album, dur_s, true);
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |st| {
                    st.media_view.apply_lyrics(generation, result, fallback);
                });
            });
        });
    }

    fn sync_clock_timer(&self) {
        self.stop_clock_timer();
        if !self.root.is_visible() || !self.is_playing.get() || self.duration_us.get() <= 0 {
            return;
        }
        let elapsed_lbl = self.elapsed_lbl.clone();
        let scrubber = self.scrubber.clone();
        let suppress = self.suppress_seek.clone();
        let anchor_pos = self.anchor_pos_us.clone();
        let anchor_time = self.anchor_time.clone();
        let dur_ref = self.duration_us.clone();
        let playing = self.is_playing.clone();
        let timer_slot = self.timer_id.clone();

        let id = glib::timeout_add_local(Duration::from_millis(CLOCK_TICK_MS), move || {
            if !playing.get() {
                timer_slot.borrow_mut().take();
                return glib::ControlFlow::Break;
            }
            let dur = dur_ref.get();
            if dur <= 0 {
                timer_slot.borrow_mut().take();
                return glib::ControlFlow::Break;
            }
            let extra = anchor_time.borrow().elapsed().as_micros() as i64;
            let pos = anchor_pos.get().saturating_add(extra).min(dur);
            elapsed_lbl.set_text(&format_clock_us(pos));
            suppress.set(true);
            scrubber.set_value((pos as f64 / dur as f64).clamp(0.0, 1.0));
            suppress.set(false);
            crate::panel::with_app_state(|st| {
                st.media_view.update_synced_highlight();
            });
            glib::ControlFlow::Continue
        });
        *self.timer_id.borrow_mut() = Some(id);
    }
}

pub fn format_clock_us(us: i64) -> String {
    let total_s = (us.max(0) / 1_000_000) as u64;
    let mins = total_s / 60;
    let secs = total_s % 60;
    format!("{mins}:{secs:02}")
}

#[allow(clippy::too_many_arguments)]
fn apply_track_to_widgets(
    t: &MprisTrack,
    eyebrow: &Label,
    status_dot: &GtkBox,
    title_lbl: &Label,
    subtitle_lbl: &Label,
    play_btn: &Button,
    prev_btn: &Button,
    next_btn: &Button,
    scrubber: &Scale,
    elapsed_lbl: &Label,
    duration_lbl: &Label,
    suppress_seek: &Rc<Cell<bool>>,
    duration_us: &Rc<Cell<i64>>,
    anchor_pos_us: &Rc<Cell<i64>>,
    anchor_time: &Rc<RefCell<Instant>>,
    is_playing: &Rc<Cell<bool>>,
    artwork_img: &Image,
    artwork_placeholder: &Label,
    art_gen: &Rc<Cell<u64>>,
) {
    eyebrow.set_text(&format!(
        "{} \u{00B7} {}",
        t.app_name.to_ascii_uppercase(),
        if t.playing { "PLAYING" } else { "PAUSED" }
    ));
    if t.playing {
        status_dot.add_css_class("playing");
        play_btn.set_label("\u{23F8}");
    } else {
        status_dot.remove_css_class("playing");
        play_btn.set_label("\u{25B6}");
    }
    title_lbl.set_text(if t.title.is_empty() {
        "Unknown Track"
    } else {
        &t.title
    });
    let sub = t.subtitle();
    subtitle_lbl.set_text(if sub.is_empty() { &t.app_name } else { &sub });
    prev_btn.set_sensitive(t.can_go_previous);
    play_btn.set_sensitive(true);
    next_btn.set_sensitive(t.can_go_next);

    let dur = t.duration_us.unwrap_or(0);
    let pos = t.position_us.unwrap_or(0).clamp(0, dur.max(0));
    duration_us.set(dur);
    anchor_pos_us.set(pos);
    *anchor_time.borrow_mut() = Instant::now();
    is_playing.set(t.playing);
    scrubber.set_sensitive(t.can_seek && dur > 0);
    duration_lbl.set_text(&format_clock_us(dur));
    elapsed_lbl.set_text(&format_clock_us(pos));
    suppress_seek.set(true);
    scrubber.set_value(if dur > 0 {
        pos as f64 / dur as f64
    } else {
        0.0
    });
    suppress_seek.set(false);

    let generation = art_gen.get().wrapping_add(1);
    art_gen.set(generation);
    if let Some(url) = t
        .art_url
        .as_deref()
        .filter(|u| artwork::is_allowed_artwork_url(u))
        .map(str::to_owned)
    {
        crate::panel::spawn_worker("flash-media-art", move || {
            let bytes = artwork::fetch_artwork_bytes(&url);
            glib::MainContext::default().invoke(move || {
                crate::panel::with_app_state(move |st| {
                    st.media_view.apply_artwork(generation, bytes);
                });
            });
        });
    } else {
        artwork_img.set_visible(false);
        artwork_placeholder.set_visible(true);
    }
}
