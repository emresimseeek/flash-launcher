//! Tasks tab UI builders for the floating Notes & Tasks window (`NotesWindowView+Tasks.swift`).

use std::rc::Rc;

use flash_core::notes::{FlashTask, TaskPriority};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Image, Label, MenuButton, Orientation, PolicyType,
    Popover, ScrolledWindow,
};

use crate::notes::NotesState;
use crate::notes::css;
use crate::notes::glyphs;
use crate::notes::model::{self, TaskFilter};
use crate::theme;

pub fn build_tasks_pane(state: &Rc<NotesState>) -> GtkBox {
    let pane = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();

    let p = theme::current_palette();
    let (today, tomorrow) = model::today_and_tomorrow_iso();

    // Quick-add bar
    let qa_bar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_S as i32)
        .valign(Align::Center)
        .css_classes(["flash-notes-quickadd-bar"])
        .build();

    let qa_wrap = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_S as i32)
        .hexpand(true)
        .valign(Align::Center)
        .css_classes(["flash-notes-quickadd-wrap"])
        .build();
    let plus_img = Image::builder()
        .pixel_size(12)
        .width_request(12)
        .height_request(12)
        .build();
    if let Some(tex) = glyphs::glyph("plus", p.text_tertiary, 1.0, 12) {
        plus_img.set_paintable(Some(&tex));
    }
    let qa_entry = Entry::builder()
        .placeholder_text("Add a task (!high, !med, today, tomorrow, YYYY-MM-DD)\u{2026}")
        .text(&*state.quick_add_text.borrow())
        .has_frame(false)
        .hexpand(true)
        .css_classes(["flash-notes-quickadd-entry"])
        .build();
    qa_wrap.append(&plus_img);
    qa_wrap.append(&qa_entry);
    qa_bar.append(&qa_wrap);

    // Priority dropdown
    let cur_prio = state.quick_add_priority.get();
    let prio_label = if cur_prio == TaskPriority::None {
        "Priority"
    } else {
        cur_prio.label()
    };
    let prio_btn = build_menu_pill(prio_label, |pop| {
        let col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .build();
        for &(level, label) in &[
            (TaskPriority::None, "None"),
            (TaskPriority::Low, "Low"),
            (TaskPriority::Medium, "Medium"),
            (TaskPriority::High, "High"),
        ] {
            let b = Button::builder().label(label).build();
            let st_c = state.clone();
            let pop_c = pop.clone();
            b.connect_clicked(move |_| {
                st_c.quick_add_priority.set(level);
                pop_c.popdown();
                st_c.refresh_view();
            });
            col.append(&b);
        }
        col
    });
    qa_bar.append(&prio_btn);

    // Due dropdown
    let cur_due = state.quick_add_due.borrow().clone();
    let due_label = if cur_due.is_empty() {
        "Due"
    } else if cur_due == today {
        "Today"
    } else if cur_due == tomorrow {
        "Tomorrow"
    } else {
        cur_due.as_str()
    };
    let today_c = today.clone();
    let tomorrow_c = tomorrow.clone();
    let due_btn = build_menu_pill(due_label, |pop| {
        let col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .build();
        for (val, label) in [
            (String::new(), "No Due Date"),
            (today_c.clone(), "Today"),
            (tomorrow_c.clone(), "Tomorrow"),
        ] {
            let b = Button::builder().label(label).build();
            let st_c = state.clone();
            let pop_c = pop.clone();
            b.connect_clicked(move |_| {
                *st_c.quick_add_due.borrow_mut() = val.clone();
                pop_c.popdown();
                st_c.refresh_view();
            });
            col.append(&b);
        }
        col
    });
    qa_bar.append(&due_btn);

    let add_btn = Button::builder()
        .label("Add")
        .valign(Align::Center)
        .sensitive(!state.quick_add_text.borrow().trim().is_empty())
        .css_classes(["flash-notes-primary-btn"])
        .build();
    {
        let add_c = add_btn.clone();
        let st_c = state.clone();
        qa_entry.connect_changed(move |e| {
            let text = e.text().to_string();
            add_c.set_sensitive(!text.trim().is_empty());
            *st_c.quick_add_text.borrow_mut() = text;
        });
    }
    {
        let st_c = state.clone();
        qa_entry.connect_activate(move |_| {
            st_c.add_task_from_quick_add();
        });
    }
    {
        let st_c = state.clone();
        add_btn.connect_clicked(move |_| {
            st_c.add_task_from_quick_add();
        });
    }
    qa_bar.append(&add_btn);
    *state.quick_add_entry.borrow_mut() = Some(qa_entry);

    pane.append(&qa_bar);
    pane.append(&hairline());

    // Filter bar
    let filter_bar = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_XS as i32)
        .valign(Align::Center)
        .css_classes(["flash-notes-filter-bar"])
        .build();
    let tasks = state.tasks.borrow();
    let active_filter = state.task_filter.get();
    for &f in TaskFilter::ALL {
        let count = model::task_count(&tasks, f, &today);
        let btn = Button::builder()
            .label(format!("{} ({count})", f.title()))
            .css_classes(if f == active_filter {
                vec!["flash-notes-tab", "active"]
            } else {
                vec!["flash-notes-tab"]
            })
            .build();
        let st_c = state.clone();
        btn.connect_clicked(move |_| {
            st_c.task_filter.set(f);
            st_c.refresh_view();
        });
        filter_bar.append(&btn);
    }

    let spacer = GtkBox::builder().hexpand(true).build();
    filter_bar.append(&spacer);

    let move_down = state.move_checked_down.get();
    let sort_btn = Button::builder()
        .tooltip_text(if move_down {
            "Completed tasks stay in All, at the bottom"
        } else {
            "Move Checked Tasks Down"
        })
        .css_classes(if move_down {
            vec!["flash-notes-icon-btn", "active"]
        } else {
            vec!["flash-notes-icon-btn"]
        })
        .build();
    let sort_img = Image::builder()
        .pixel_size(14)
        .width_request(14)
        .height_request(14)
        .build();
    let sort_glyph = if move_down {
        "sort-down-fill"
    } else {
        "sort-down"
    };
    let sort_color = if move_down {
        p.accent_text
    } else {
        p.text_secondary
    };
    if let Some(tex) = glyphs::glyph(sort_glyph, sort_color, 1.0, 14) {
        sort_img.set_paintable(Some(&tex));
    }
    sort_btn.set_child(Some(&sort_img));
    {
        let st_c = state.clone();
        sort_btn.connect_clicked(move |_| {
            let next = !st_c.move_checked_down.get();
            st_c.set_move_checked_down(next);
        });
    }
    filter_bar.append(&sort_btn);

    pane.append(&filter_bar);
    pane.append(&hairline());

    // Task list body
    let visible = model::filter_tasks(&tasks, active_filter, &today, move_down);
    if visible.is_empty() {
        let empty = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .halign(Align::Center)
            .valign(Align::Center)
            .vexpand(true)
            .build();
        empty.append(
            &Label::builder()
                .label(format!("No tasks in {}", active_filter.title()))
                .css_classes(["flash-notes-empty"])
                .build(),
        );
        pane.append(&empty);
    } else {
        let list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(css::SPACE_XS as i32)
            .margin_top(css::SPACE_M as i32)
            .margin_bottom(css::SPACE_M as i32)
            .margin_start(css::SPACE_M as i32)
            .margin_end(css::SPACE_M as i32)
            .build();
        let focused_id = state.focused_task_id.borrow().clone();
        for task in visible {
            let is_focused = focused_id.as_deref() == Some(task.id.as_str());
            list.append(&build_task_row(state, task, is_focused, &today, &tomorrow));
        }
        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .overlay_scrolling(true)
            .vexpand(true)
            .hexpand(true)
            .css_classes(["flash-notes-scroll"])
            .child(&list)
            .build();
        pane.append(&scroll);
    }
    drop(tasks);
    pane
}

fn build_task_row(
    state: &Rc<NotesState>,
    task: &FlashTask,
    is_focused: bool,
    today: &str,
    tomorrow: &str,
) -> GtkBox {
    let p = theme::current_palette();
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(css::SPACE_S as i32)
        .valign(Align::Center)
        .css_classes(if is_focused {
            vec!["flash-notes-task-row", "focused"]
        } else {
            vec!["flash-notes-task-row"]
        })
        .build();

    let check_btn = Button::builder()
        .width_request(css::CHECKBOX_SIZE)
        .height_request(css::CHECKBOX_SIZE)
        .valign(Align::Center)
        .tooltip_text(if task.completed {
            "Reopen Task"
        } else {
            "Complete Task"
        })
        .css_classes(["flash-notes-icon-btn"])
        .build();
    let check_img = Image::builder()
        .pixel_size(15)
        .width_request(15)
        .height_request(15)
        .build();
    let (gname, gcol) = if task.completed {
        ("check-circle", p.status_success)
    } else {
        ("circle", p.text_secondary)
    };
    if let Some(tex) = glyphs::glyph(gname, gcol, 1.0, 15) {
        check_img.set_paintable(Some(&tex));
    }
    check_btn.set_child(Some(&check_img));
    {
        let st_c = state.clone();
        let id = task.id.clone();
        check_btn.connect_clicked(move |_| {
            *st_c.focused_task_id.borrow_mut() = Some(id.clone());
            st_c.toggle_task(&id);
        });
    }
    row.append(&check_btn);

    let text_col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(Align::Center)
        .build();
    let title_lbl = Label::builder()
        .label(&task.title)
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .css_classes(if task.completed {
            vec!["flash-notes-task-title", "done"]
        } else {
            vec!["flash-notes-task-title"]
        })
        .build();
    if task.completed {
        let attrs = gtk4::pango::AttrList::new();
        attrs.insert(gtk4::pango::AttrInt::new_strikethrough(true));
        title_lbl.set_attributes(Some(&attrs));
    }
    text_col.append(&title_lbl);
    if !task.notes.is_empty() {
        text_col.append(
            &Label::builder()
                .label(&task.notes)
                .xalign(0.0)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .css_classes(["flash-notes-task-notes"])
                .build(),
        );
    }
    let click = gtk4::GestureClick::new();
    {
        let st_c = state.clone();
        let id = task.id.clone();
        click.connect_pressed(move |_, _, _, _| {
            *st_c.focused_task_id.borrow_mut() = Some(id.clone());
            st_c.refresh_view();
        });
    }
    text_col.add_controller(click);
    row.append(&text_col);

    if !task.due_date.is_empty() {
        let overdue = !task.completed && task.due_date.as_str() < today;
        let label = if task.due_date == today {
            "Today"
        } else {
            task.due_date.as_str()
        };
        row.append(
            &Label::builder()
                .label(label)
                .css_classes(if overdue {
                    vec!["flash-notes-task-due", "overdue"]
                } else {
                    vec!["flash-notes-task-due"]
                })
                .build(),
        );
    }

    if task.priority != TaskPriority::None {
        let cls = match task.priority {
            TaskPriority::High => "high",
            TaskPriority::Medium => "medium",
            TaskPriority::Low => "low",
            TaskPriority::None => "",
        };
        row.append(
            &Label::builder()
                .label(model::priority_label(task.priority))
                .valign(Align::Center)
                .css_classes(["flash-notes-priority-badge", cls])
                .build(),
        );
    }

    if is_focused {
        let id_menu = task.id.clone();
        let today_c = today.to_owned();
        let tomorrow_c = tomorrow.to_owned();
        let pop = Popover::builder()
            .has_arrow(false)
            .css_classes(["flash-notes-popover"])
            .build();
        let col = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .build();
        for &(level, label) in &[
            (TaskPriority::High, "Priority: High"),
            (TaskPriority::Medium, "Priority: Medium"),
            (TaskPriority::Low, "Priority: Low"),
            (TaskPriority::None, "Priority: None"),
        ] {
            let b = Button::builder().label(label).build();
            let st_c = state.clone();
            let id_c = id_menu.clone();
            let pop_c = pop.clone();
            b.connect_clicked(move |_| {
                pop_c.popdown();
                st_c.set_task_priority(&id_c, level);
            });
            col.append(&b);
        }
        col.append(&hairline());
        for (due_val, label) in [
            (today_c, "Due Today"),
            (tomorrow_c, "Due Tomorrow"),
            (String::new(), "Clear Due Date"),
        ] {
            let b = Button::builder().label(label).build();
            let st_c = state.clone();
            let id_c = id_menu.clone();
            let pop_c = pop.clone();
            b.connect_clicked(move |_| {
                pop_c.popdown();
                st_c.set_task_due_date(&id_c, &due_val);
            });
            col.append(&b);
        }
        pop.set_child(Some(&col));
        let more_btn = MenuButton::builder()
            .popover(&pop)
            .css_classes(["flash-notes-icon-btn"])
            .build();
        let more_img = Image::builder()
            .pixel_size(14)
            .width_request(14)
            .height_request(14)
            .build();
        if let Some(tex) = glyphs::glyph("ellipsis", p.text_secondary, 1.0, 14) {
            more_img.set_paintable(Some(&tex));
        }
        more_btn.set_child(Some(&more_img));
        row.append(&more_btn);

        let del_btn = Button::builder()
            .tooltip_text("Delete Task")
            .css_classes(["flash-notes-icon-btn"])
            .build();
        let del_img = Image::builder()
            .pixel_size(13)
            .width_request(13)
            .height_request(13)
            .build();
        if let Some(tex) = glyphs::glyph("trash", p.text_tertiary, 1.0, 13) {
            del_img.set_paintable(Some(&tex));
        }
        del_btn.set_child(Some(&del_img));
        {
            let st_c = state.clone();
            let id_c = task.id.clone();
            del_btn.connect_clicked(move |_| {
                st_c.delete_task(&id_c);
            });
        }
        row.append(&del_btn);
    }

    row
}

fn build_menu_pill(label: &str, build_items: impl FnOnce(&Popover) -> GtkBox) -> MenuButton {
    let pop = Popover::builder()
        .has_arrow(false)
        .css_classes(["flash-notes-popover"])
        .build();
    let content = build_items(&pop);
    pop.set_child(Some(&content));
    MenuButton::builder()
        .label(label)
        .valign(Align::Center)
        .popover(&pop)
        .css_classes(["flash-notes-menu-btn"])
        .build()
}

pub fn hairline() -> GtkBox {
    GtkBox::builder()
        .hexpand(true)
        .height_request(1)
        .css_classes(["flash-notes-hairline"])
        .build()
}
