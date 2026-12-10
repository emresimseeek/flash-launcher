//! Clipboard activation: primary paste, alternate copy, ranking, disk promotion and races.

use std::sync::{Arc, Weak};

use super::super::test_support::{fixture, id_of};
use super::super::{ClipboardPlugin, DISK_SLOT, hex};
use crate::abi::{Pick, Scope};
use crate::action::Action;
use crate::error::ErrorKind;
use crate::plugin::Plugin;
use crate::test_support::records::kind;

/// Picks the older of two clips and returns the action and the clip's last use before and after.
fn pick_older(name: &str, pick: Pick) -> (Action, i64, i64) {
    let f = fixture(name);
    f.copy_text("older");
    f.copy_text("newer");
    f.flush();
    let before = f.core.clip_get(&id_of("older")).unwrap().last_used_at;
    let n = f.search("older", Scope::Clipboard, 0);
    let first = f.block(n);
    f.tick();
    let action = f.core.activate(n, first.block_no, 0, pick).unwrap();
    f.flush();
    let after = f.core.clip_get(&id_of("older")).unwrap().last_used_at;
    assert_eq!(f.browse(), ["older", "newer"]);
    (action, before, after)
}

#[test]
fn primary_pick_pastes_the_clip() {
    let (action, before, after) = pick_older("pick-primary", Pick::Primary);
    assert_eq!(action, Action::PasteClip(id_of("older")));
    assert!(after > before, "a paste from history is a use");
}

#[test]
fn alternate_pick_copies_the_clip() {
    let (action, before, after) = pick_older("pick-alternate", Pick::Alternate);
    assert_eq!(action, Action::CopyClip(id_of("older")));
    assert!(
        after > before,
        "a copy from history is a use, as a paste is"
    );
}

#[test]
fn activating_a_clip_teaches_no_ranking() {
    let f = fixture("activate-no-rank");
    f.copy_text("older");
    f.copy_text("newer");
    let generation = f.core.ranking_snapshot().generation();
    let n = f.search("older", Scope::Clipboard, 0);
    let first = f.block(n);
    f.tick();
    let _ = f
        .core
        .activate(n, first.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(
        f.core.ranking_snapshot().generation(),
        generation,
        "clips teach no ranking"
    );
}

#[test]
fn activating_an_invalid_or_unknown_clip_id_fails() {
    let f = fixture("activate-errors");
    let plugin = f.plugin();
    assert_eq!(
        kind(Plugin::activate(&*plugin, "zz", "", Pick::Primary)),
        Err(ErrorKind::InvalidArgument)
    );
    let unknown = hex(&[7; 32]);
    assert_eq!(
        kind(Plugin::activate(&*plugin, &unknown, "", Pick::Primary)),
        Err(ErrorKind::NotFound)
    );
}

#[test]
fn a_disk_only_clip_enters_the_mirror_when_picked() {
    let f = fixture("activate-disk");
    f.copy_text("from disk");
    f.copy_text("in ram");
    f.flush();
    f.core.test_set_clip_mirror_cap(1).unwrap();
    let (_, second) = f.clip_blocks("disk");
    assert_eq!(second.rows[0].title, "from disk");
    assert!(second.rows[0].slot & DISK_SLOT != 0);
    let action = f
        .core
        .activate(second.query_no, second.block_no, 0, Pick::Primary)
        .unwrap();
    assert_eq!(action, Action::PasteClip(id_of("from disk")));
    assert_eq!(
        f.browse(),
        ["from disk"],
        "the cap is 1, so it replaced the other"
    );
}

#[test]
fn a_clip_deleted_while_it_is_picked_never_comes_back() {
    let f = fixture("activate-delete-race");
    f.copy_text("picked and deleted");
    f.copy_text("stays");
    f.flush();
    f.core.test_set_clip_mirror_cap(1).unwrap();
    let plugin = f.plugin();
    let weak: Weak<ClipboardPlugin> = Arc::downgrade(&plugin);
    // Lands between the activation's unlocked disk read and its lock.
    *plugin.activation_hook.lock().unwrap() = Some(Box::new(move || {
        let plugin = weak.upgrade().unwrap();
        plugin.delete(&id_of("picked and deleted")).unwrap();
    }));
    assert_eq!(
        kind(Plugin::activate(
            &*plugin,
            &id_of("picked and deleted"),
            "",
            Pick::Primary
        )),
        Err(ErrorKind::NotFound)
    );
    assert!(
        plugin.activation_hook.lock().unwrap().is_none(),
        "the hook ran"
    );
    assert_eq!(f.browse(), ["stays"]);
}

#[test]
fn a_clip_evicted_while_it_is_picked_is_read_from_disk() {
    let f = fixture("activate-evict-race");
    f.copy_text("picked");
    f.copy_text("newer");
    f.flush();
    f.core.test_set_clip_mirror_cap(2).unwrap();
    let plugin = f.plugin();
    let weak: Weak<ClipboardPlugin> = Arc::downgrade(&plugin);
    // In the mirror at the check, evicted by the cap hook before the lock.
    *plugin.activation_hook.lock().unwrap() = Some(Box::new(move || {
        weak.upgrade().unwrap().set_mirror_cap(1).unwrap();
    }));
    let action = Plugin::activate(&*plugin, &id_of("picked"), "", Pick::Primary).unwrap();
    assert_eq!(action, Action::PasteClip(id_of("picked")));
    assert_eq!(f.browse(), ["picked"]);
}
