//! Keyboard shortcut dispatcher for the floating Notes & Tasks window.

use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use super::NotesState;
use super::model::{self, EditorMode, NotesTab};

impl NotesState {
    pub(super) fn handle_key(
        self: &Rc<Self>,
        keyval: gdk::Key,
        mods: gdk::ModifierType,
    ) -> glib::Propagation {
        let primary = mods.contains(gdk::ModifierType::CONTROL_MASK)
            || mods.contains(gdk::ModifierType::SUPER_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);

        if primary && !shift && !alt {
            match keyval {
                gdk::Key::_1 => {
                    self.active_tab.set(NotesTab::Notes);
                    self.refresh_view();
                    return glib::Propagation::Stop;
                }
                gdk::Key::_2 => {
                    self.active_tab.set(NotesTab::Tasks);
                    self.refresh_view();
                    return glib::Propagation::Stop;
                }
                gdk::Key::n | gdk::Key::N => {
                    if self.active_tab.get() == NotesTab::Notes {
                        self.create_new_note_ref();
                        self.refresh_view();
                        if let Some(t) = self.title_entry.borrow().as_ref() {
                            t.grab_focus();
                        }
                    } else if let Some(q) = self.quick_add_entry.borrow().as_ref() {
                        q.grab_focus();
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::f | gdk::Key::F => {
                    if self.active_tab.get() == NotesTab::Notes {
                        self.is_sidebar_visible.set(true);
                        self.refresh_view();
                        if let Some(s) = self.search_entry.borrow().as_ref() {
                            s.grab_focus();
                        }
                    } else if let Some(q) = self.quick_add_entry.borrow().as_ref() {
                        q.grab_focus();
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::p | gdk::Key::P => {
                    if self.active_tab.get() == NotesTab::Notes
                        && self.selected_note_id.borrow().is_some()
                    {
                        self.flush_autosave();
                        let next = if self.editor_mode.get() == EditorMode::Edit {
                            EditorMode::Preview
                        } else {
                            EditorMode::Edit
                        };
                        self.editor_mode.set(next);
                        self.refresh_view();
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::backslash => {
                    if self.active_tab.get() == NotesTab::Notes {
                        self.is_sidebar_visible.set(!self.is_sidebar_visible.get());
                        self.refresh_view();
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::bracketleft => {
                    if self.active_tab.get() == NotesTab::Notes {
                        self.select_adjacent_note(-1);
                    } else {
                        self.select_adjacent_task(-1);
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::bracketright => {
                    if self.active_tab.get() == NotesTab::Notes {
                        self.select_adjacent_note(1);
                    } else {
                        self.select_adjacent_task(1);
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    if self.active_tab.get() == NotesTab::Tasks {
                        let id = self.focused_task_id.borrow().clone().or_else(|| {
                            let (today, _) = model::today_and_tomorrow_iso();
                            model::filter_tasks(
                                &self.tasks.borrow(),
                                self.task_filter.get(),
                                &today,
                                self.move_checked_down.get(),
                            )
                            .first()
                            .map(|t| t.id.clone())
                        });
                        if let Some(id) = id {
                            self.toggle_task(&id);
                        }
                        return glib::Propagation::Stop;
                    }
                }
                gdk::Key::BackSpace | gdk::Key::Delete => {
                    if self.active_tab.get() == NotesTab::Notes {
                        if let Some(id) = self.selected_note_id.borrow().clone() {
                            self.delete_note(&id);
                        }
                    } else if let Some(id) = self.focused_task_id.borrow().clone() {
                        self.delete_task(&id);
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::w | gdk::Key::W => {
                    self.window.close();
                    return glib::Propagation::Stop;
                }
                _ => {}
            }
        }
        if primary && shift && !alt {
            match keyval {
                gdk::Key::p | gdk::Key::P if self.active_tab.get() == NotesTab::Notes => {
                    self.toggle_pin_selected_note();
                    return glib::Propagation::Stop;
                }
                gdk::Key::t | gdk::Key::T => {
                    self.is_always_on_top.set(!self.is_always_on_top.get());
                    self.refresh_view();
                    return glib::Propagation::Stop;
                }
                gdk::Key::e | gdk::Key::E if self.active_tab.get() == NotesTab::Notes => {
                    self.export_selected_note();
                    return glib::Propagation::Stop;
                }
                gdk::Key::bracketleft | gdk::Key::braceleft
                    if self.active_tab.get() == NotesTab::Tasks =>
                {
                    self.task_filter.set(self.task_filter.get().cycle(-1));
                    self.refresh_view();
                    return glib::Propagation::Stop;
                }
                gdk::Key::bracketright | gdk::Key::braceright
                    if self.active_tab.get() == NotesTab::Tasks =>
                {
                    self.task_filter.set(self.task_filter.get().cycle(1));
                    self.refresh_view();
                    return glib::Propagation::Stop;
                }
                _ => {}
            }
        }
        if alt && !primary && !shift {
            if keyval == gdk::Key::Up {
                if self.active_tab.get() == NotesTab::Notes {
                    self.select_adjacent_note(-1);
                } else {
                    self.select_adjacent_task(-1);
                }
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::Down {
                if self.active_tab.get() == NotesTab::Notes {
                    self.select_adjacent_note(1);
                } else {
                    self.select_adjacent_task(1);
                }
                return glib::Propagation::Stop;
            }
        }
        if keyval == gdk::Key::Escape {
            if self.active_tab.get() == NotesTab::Notes {
                if !self.search_query.borrow().is_empty() {
                    self.search_query.borrow_mut().clear();
                    self.refresh_view();
                } else if self.editor_mode.get() == EditorMode::Preview {
                    self.editor_mode.set(EditorMode::Edit);
                    self.refresh_view();
                } else {
                    self.window.close();
                }
            } else if !self.quick_add_text.borrow().is_empty() {
                self.quick_add_text.borrow_mut().clear();
                self.refresh_view();
            } else {
                self.window.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    }
}
