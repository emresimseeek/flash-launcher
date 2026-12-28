//! Search page matching `SearchPage.swift`.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Orientation, Widget};

use crate::settings::SettingsContext;
use crate::settings::css;
use crate::settings::kit;

pub fn build(ctx: &Rc<SettingsContext>) -> Widget {
    let stack = kit::page_stack();
    let error_slot = GtkBox::builder().orientation(Orientation::Vertical).build();
    let set_error = {
        let slot = error_slot.clone();
        Rc::new(move |msg: Option<String>| {
            while let Some(c) = slot.first_child() {
                slot.remove(&c);
            }
            if let Some(m) = msg {
                slot.append(&kit::note_error(&m));
            }
        })
    };

    // Show in root search
    let (src_sec, src_card) = kit::section("Show in root search");
    let sources = ctx.core.root_sources().unwrap_or_default();
    if sources.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row"])
            .build();
        empty.append(&kit::note_muted("No toggleable root sources reported."));
        src_card.append(&empty);
    } else {
        for source in sources {
            let name = source.name.to_owned();
            let ctx_c = ctx.clone();
            let err_c = set_error.clone();
            let sw = kit::switch(!source.is_off, move |enabled| {
                let mut list = ctx_c.store.get_string_list("root.sources_off");
                list.retain(|s| s != &name);
                if !enabled {
                    list.push(name.clone());
                }
                err_c(ctx_c.store.set_string_list("root.sources_off", &list).err());
            });
            kit::card_row(&src_card, source.title, None, true, &sw);
        }
    }
    stack.append(&src_sec);

    // Root search sensitivity
    let (sens_sec, sens_card) = kit::section("Root search sensitivity");
    {
        let sens = ctx.store.get_string("root.sensitivity");
        let opts = vec![
            ("low".to_owned(), "Low (more results)".to_owned()),
            ("high".to_owned(), "High (letters in a row)".to_owned()),
        ];
        let ctx_c = ctx.clone();
        let err_c = set_error.clone();
        let dd = kit::dropdown(&opts, &sens, move |val| {
            err_c(ctx_c.store.set_string("root.sensitivity", &val).err());
        });
        kit::card_row(&sens_card, "Matching", None, true, &dd);
    }
    stack.append(&sens_sec);

    // Disabled items
    let (dis_sec, dis_card) = kit::section("Disabled");
    let disabled = ctx.core.disabled_items().unwrap_or_default();
    if disabled.is_empty() {
        let empty = GtkBox::builder()
            .css_classes(["flash-settings-row"])
            .build();
        empty.append(&kit::note_muted("Disable items from their Actions menu."));
        dis_card.append(&empty);
    } else {
        for item in disabled {
            let label = if item.is_missing {
                format!("{} (missing)", item.item_key)
            } else {
                item.title.clone()
            };
            let ctx_c = ctx.clone();
            let key_c = item.item_key.clone();
            let err_c = set_error.clone();
            let btn = kit::button("Enable", move || match ctx_c.core.item_enable(&key_c) {
                Ok(()) => {
                    err_c(None);
                    ctx_c.rebuild_current_page();
                }
                Err(e) => err_c(Some(e.to_string())),
            });
            kit::card_row(&dis_card, &label, None, true, &btn);
        }
    }
    stack.append(&dis_sec);
    stack.append(&error_slot);

    kit::page_scroll(css::GENERAL_MAX_WIDTH, &stack).upcast()
}
