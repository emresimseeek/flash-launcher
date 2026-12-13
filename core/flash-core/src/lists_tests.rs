use super::lists::{LIST_HEADER_LEN, ListKind, PAIR_RECORD_LEN, pairs_block, quicklinks_block};
use crate::plugins::quicklinks::Quicklink;
use crate::plugins::snippets::Snippet;
use crate::test_support::block::u32_at;

fn text(b: &[u8], record_at: usize) -> &str {
    let base = u32_at(b, 16) as usize;
    let (off, len) = (
        u32_at(b, record_at) as usize,
        u32_at(b, record_at + 4) as usize,
    );
    let end = base + off + len;
    assert!(end <= u32_at(b, 20) as usize, "text ref past total_len");
    std::str::from_utf8(&b[base + off..end]).unwrap()
}

#[test]
fn pin_records_carry_one_key_each_in_order() {
    let empty = crate::lists::pins_block(&[]).unwrap();
    assert_eq!(empty.len(), LIST_HEADER_LEN);
    assert_eq!(u32_at(&empty, 12), 6);
    let keys = [
        "apps:com.apple.Safari".to_owned(),
        "commands:system.lock".to_owned(),
    ];
    let b = crate::lists::pins_block(&keys).unwrap();
    assert_eq!(
        [4, 8, 12].map(|at| u32_at(&b, at)),
        [
            2,
            u32::try_from(crate::lists::PIN_RECORD_LEN).unwrap(),
            ListKind::Pins as u32
        ]
    );
    assert_eq!(text(&b, LIST_HEADER_LEN), keys[0]);
    assert_eq!(
        text(&b, LIST_HEADER_LEN + crate::lists::PIN_RECORD_LEN),
        keys[1]
    );
}

#[test]
fn an_empty_list_is_just_the_header() {
    let b = pairs_block(ListKind::Aliases, &[]).unwrap();
    assert_eq!(b.len(), LIST_HEADER_LEN);
    assert_eq!(
        [0, 4, 8, 12, 16, 20].map(|at| u32_at(&b, at)),
        [1, 0, 16, 2, 24, 24]
    );
}

#[test]
fn quicklink_records_carry_the_id_and_two_texts() {
    let links = [
        Quicklink {
            id: 7,
            name: "gh".into(),
            url_template: "https://github.com/search?q={query}".into(),
            open_with: "com.apple.Safari".into(),
            tags: "Dev\nWork".into(),
            is_app_missing: true,
            opens_in: 0,
            prefer_existing_tab: false,
        },
        Quicklink {
            id: 9,
            name: "Search Wikipedia".into(),
            url_template: "https://en.wikipedia.org/w/index.php?search={query}".into(),
            open_with: String::new(),
            tags: String::new(),
            is_app_missing: false,
            opens_in: 0,
            prefer_existing_tab: false,
        },
    ];
    let b = quicklinks_block(&links).unwrap();
    assert_eq!(u32_at(&b, 4), 2);
    assert_eq!(
        u32_at(&b, 8) as usize,
        crate::lists::QUICKLINK_RECORD_V2_LEN
    );
    assert_eq!(u32_at(&b, 12), ListKind::Quicklinks as u32);
    assert_eq!(
        u32_at(&b, 16) as usize,
        LIST_HEADER_LEN + 2 * crate::lists::QUICKLINK_RECORD_V2_LEN
    );
    assert_eq!(u32_at(&b, 20) as usize, b.len());
    let second = LIST_HEADER_LEN + crate::lists::QUICKLINK_RECORD_V2_LEN;
    assert_eq!(
        i64::from_le_bytes(b[second..second + 8].try_into().unwrap()),
        9
    );
    assert_eq!(text(&b, second + 8), "Search Wikipedia");
    assert_eq!(text(&b, LIST_HEADER_LEN + 16), links[0].url_template);
    assert_eq!(text(&b, LIST_HEADER_LEN + 24), "com.apple.Safari");
    assert_eq!(text(&b, LIST_HEADER_LEN + 32), "Dev\nWork");
    assert_eq!(
        u32_at(&b, LIST_HEADER_LEN + 40),
        crate::plugins::quicklinks_link::QUICKLINK_FLAG_APP_MISSING
    );
}

#[test]
fn pair_records_stride_by_sixteen() {
    let b = pairs_block(
        ListKind::Hotkeys,
        &[
            ("F5".into(), "apps:a".into()),
            ("shift+cmd+KeyS".into(), "apps:b".into()),
        ],
    )
    .unwrap();
    let second = LIST_HEADER_LEN + PAIR_RECORD_LEN;
    assert_eq!(text(&b, second), "shift+cmd+KeyS");
    assert_eq!(text(&b, second + 8), "apps:b");
    assert_eq!(u32_at(&b, 12), 3);
}

#[test]
fn a_clip_is_one_72_byte_record() {
    let clip = crate::plugins::clipboard::Clip {
        hex: "ab".repeat(32),
        kind: crate::plugins::clipboard::ClipKind::Image,
        formats: 0,
        copied_at: 5,
        last_used_at: 9,
        text: String::new(),
        source_app: "com.example".into(),
        image_path: Some("/data/images/x.png".into()),
        html_path: None,
        rtf_path: None,
    };
    let b = crate::lists::clip_block(&clip).unwrap();
    assert_eq!(u32_at(&b, 4), 1);
    assert_eq!(u32_at(&b, 8) as usize, crate::lists::CLIP_RECORD_LEN);
    assert_eq!(u32_at(&b, 12), ListKind::Clip as u32);
    assert_eq!(ListKind::Clip as u32, 4);
    let r = LIST_HEADER_LEN;
    assert_eq!(i64::from_le_bytes(b[r..r + 8].try_into().unwrap()), 5);
    assert_eq!(i64::from_le_bytes(b[r + 8..r + 16].try_into().unwrap()), 9);
    assert_eq!(u32_at(&b, r + 16), 2);
    assert_eq!(text(&b, r + 24), "ab".repeat(32));
    assert_eq!(text(&b, r + 32), "");
    assert_eq!(text(&b, r + 40), "com.example");
    assert_eq!(text(&b, r + 48), "/data/images/x.png");
    assert_eq!(text(&b, r + 56), "");
    assert_eq!(
        u32_at(&b, 16) as usize,
        LIST_HEADER_LEN + crate::lists::CLIP_RECORD_LEN
    );
}

#[test]
fn snippet_records_are_forty_eight_bytes_v2_with_flags_and_tags() {
    let snippets = [
        Snippet {
            id: 3,
            name: "Mail address".into(),
            keyword: "@@mail".into(),
            text: "someone@example.com".into(),
            tags: "Work".into(),
            is_disabled: false,
        },
        Snippet {
            id: 8,
            name: "İmza".into(),
            keyword: ";imza".into(),
            text: "Saygılarımla,\nAlex".into(),
            tags: String::new(),
            is_disabled: true,
        },
    ];
    let b = crate::lists::snippets_block(&snippets).unwrap();
    assert_eq!(u32_at(&b, 4), 2);
    assert_eq!(u32_at(&b, 8) as usize, crate::lists::SNIPPET_RECORD_V2_LEN);
    assert_eq!(crate::lists::SNIPPET_RECORD_LEN, 40);
    assert_eq!(crate::lists::SNIPPET_RECORD_V2_LEN, 48);
    assert_eq!(u32_at(&b, 12), ListKind::Snippets as u32);
    assert_eq!(ListKind::Snippets as u32, 5);
    let second = LIST_HEADER_LEN + crate::lists::SNIPPET_RECORD_V2_LEN;
    assert_eq!(
        i64::from_le_bytes(b[second..second + 8].try_into().unwrap()),
        8
    );
    assert_eq!(u32_at(&b, LIST_HEADER_LEN + 8), 0);
    assert_eq!(u32_at(&b, second + 8), crate::lists::SNIPPET_FLAG_DISABLED);
    assert_eq!(u32_at(&b, second + 12), 0, "reserved");
    assert_eq!(text(&b, second + 16), "İmza");
    assert_eq!(text(&b, second + 24), ";imza");
    assert_eq!(text(&b, second + 32), "Saygılarımla,\nAlex");
    assert_eq!(text(&b, LIST_HEADER_LEN + 24), "@@mail");
    assert_eq!(text(&b, LIST_HEADER_LEN + 40), "Work");
}
