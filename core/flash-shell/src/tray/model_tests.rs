use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "test wire packet builder mirrors NOTIFYICONDATA32 fields"
)]
fn make_packet(
    message: u32,
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    cb_msg: u32,
    hicon: u32,
    tip: &str,
    state: (u32, u32),
    version: u32,
    guid: Option<[u8; 16]>,
) -> Vec<u8> {
    let total = PREFIX_LEN + usize::try_from(cb_size).unwrap_or(0);
    let mut buf = vec![0u8; total];
    buf[0..4].copy_from_slice(&SHELLTRAY_SIGNATURE.to_le_bytes());
    buf[4..8].copy_from_slice(&message.to_le_bytes());
    let nid = &mut buf[PREFIX_LEN..];
    nid[0..4].copy_from_slice(&cb_size.to_le_bytes());
    nid[4..8].copy_from_slice(&hwnd.to_le_bytes());
    nid[8..12].copy_from_slice(&uid.to_le_bytes());
    nid[12..16].copy_from_slice(&flags.to_le_bytes());
    nid[16..20].copy_from_slice(&cb_msg.to_le_bytes());
    nid[20..24].copy_from_slice(&hicon.to_le_bytes());
    let max_units = if nid.len() >= TIP_V2_END { 127 } else { 63 };
    for (i, u) in tip.encode_utf16().take(max_units).enumerate() {
        let off = HEADER_LEN + i * 2;
        if off + 2 <= nid.len() {
            nid[off..off + 2].copy_from_slice(&u.to_le_bytes());
        }
    }
    if nid.len() >= STATE_OFFSET + 8 {
        nid[STATE_OFFSET..STATE_OFFSET + 4].copy_from_slice(&state.0.to_le_bytes());
        nid[STATE_OFFSET + 4..STATE_OFFSET + 8].copy_from_slice(&state.1.to_le_bytes());
    }
    if nid.len() >= VERSION_OFFSET + 4 {
        nid[VERSION_OFFSET..VERSION_OFFSET + 4].copy_from_slice(&version.to_le_bytes());
    }
    if let Some(g) = guid
        && nid.len() >= GUID_OFFSET + 16
    {
        nid[GUID_OFFSET..GUID_OFFSET + 16].copy_from_slice(&g);
    }
    buf
}

#[test]
fn parses_v4_add_with_utf16_tip_and_guid() {
    let guid = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let pkt = make_packet(
        NIM_ADD,
        956,
        0x0012_3456,
        7,
        NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID,
        0x0401,
        0x00AB_CDEF,
        "Chat App — Online",
        (0, 0),
        0,
        Some(guid),
    );
    let cmd = parse_shelltraydata(&pkt).expect("valid v4 packet");
    assert_eq!(
        cmd,
        TrayCommand::Add(TrayPayload {
            key: TrayKey {
                hwnd: 0x0012_3456,
                uid: 7,
            },
            guid: Some(guid),
            flags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID,
            callback_message: Some(0x0401),
            hicon: Some(0x00AB_CDEF),
            tooltip: Some("Chat App — Online".to_owned()),
            hidden: None,
            version: 0,
        })
    );
}

#[test]
fn sign_extends_high_bit_32bit_handles() {
    let pkt = make_packet(
        NIM_ADD,
        152,
        0x8001_0002,
        1,
        NIF_ICON | NIF_TIP,
        0,
        0xFFFF_0010,
        "Legacy v1",
        (0, 0),
        0,
        None,
    );
    let cmd = parse_shelltraydata(&pkt).expect("valid v1 packet");
    match cmd {
        TrayCommand::Add(p) => {
            assert_eq!(p.key.hwnd, 0xFFFF_FFFF_8001_0002);
            assert_eq!(p.hicon, Some(-65_520));
            assert_eq!(p.tooltip.as_deref(), Some("Legacy v1"));
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn parses_modify_hidden_set_version_and_delete() {
    let modify_pkt = make_packet(
        NIM_MODIFY,
        956,
        0x44,
        2,
        NIF_STATE | NIF_TIP,
        0,
        0,
        "Hidden tool",
        (NIS_HIDDEN, NIS_HIDDEN),
        0,
        None,
    );
    assert_eq!(
        parse_shelltraydata(&modify_pkt),
        Some(TrayCommand::Modify(TrayPayload {
            key: TrayKey { hwnd: 0x44, uid: 2 },
            guid: None,
            flags: NIF_STATE | NIF_TIP,
            callback_message: None,
            hicon: None,
            tooltip: Some("Hidden tool".to_owned()),
            hidden: Some(true),
            version: 0,
        }))
    );

    let ver_pkt = make_packet(NIM_SETVERSION, 956, 0x44, 2, 0, 0, 0, "", (0, 0), 4, None);
    assert_eq!(
        parse_shelltraydata(&ver_pkt),
        Some(TrayCommand::SetVersion {
            key: TrayKey { hwnd: 0x44, uid: 2 },
            guid: None,
            version: 4,
        })
    );

    let del_pkt = make_packet(NIM_DELETE, 956, 0x44, 2, 0, 0, 0, "", (0, 0), 0, None);
    assert_eq!(
        parse_shelltraydata(&del_pkt),
        Some(TrayCommand::Delete {
            key: TrayKey { hwnd: 0x44, uid: 2 },
            guid: None,
        })
    );
}

#[test]
fn rejects_malformed_or_short_buffers() {
    assert_eq!(parse_shelltraydata(&[]), None);
    assert_eq!(parse_shelltraydata(&[0u8; 31]), None);
    let mut bad_sig = make_packet(NIM_ADD, 152, 1, 1, 0, 0, 0, "", (0, 0), 0, None);
    bad_sig[0] = 0xFF;
    assert_eq!(parse_shelltraydata(&bad_sig), None);

    let mut tiny_cb = make_packet(NIM_ADD, 152, 1, 1, 0, 0, 0, "", (0, 0), 0, None);
    tiny_cb[8..12].copy_from_slice(&12u32.to_le_bytes());
    assert_eq!(parse_shelltraydata(&tiny_cb), None);

    let bad_msg = make_packet(99, 152, 1, 1, 0, 0, 0, "", (0, 0), 0, None);
    assert_eq!(parse_shelltraydata(&bad_msg), None);
}

#[test]
fn store_preserves_order_and_dedups_by_guid() {
    let mut store = TrayStore::new();
    let g1 = [0xAA; 16];
    let bmp = TrayBitmap {
        width: 1,
        height: 1,
        pixels: vec![10, 20, 30, 255],
    };

    let add1 = parse_shelltraydata(&make_packet(
        NIM_ADD,
        956,
        0x100,
        1,
        NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID,
        0x500,
        0x10,
        "First\nLine 2",
        (0, 0),
        0,
        Some(g1),
    ))
    .unwrap();
    assert!(store.apply(TrayUpdate {
        command: add1,
        bitmap: Some(bmp.clone()),
        fallback_name: Some("first.exe".to_owned()),
    }));

    let add2 = parse_shelltraydata(&make_packet(
        NIM_ADD,
        956,
        0x200,
        2,
        NIF_MESSAGE | NIF_TIP,
        0x501,
        0,
        "Second",
        (0, 0),
        0,
        None,
    ))
    .unwrap();
    assert!(store.apply(TrayUpdate {
        command: add2,
        bitmap: None,
        fallback_name: None,
    }));

    // Re-adding the same GUID with a different hwnd/uid updates in place without duplicating.
    let dedup = parse_shelltraydata(&make_packet(
        NIM_ADD,
        956,
        0x101,
        9,
        NIF_TIP | NIF_GUID,
        0,
        0,
        "First Updated",
        (0, 0),
        0,
        Some(g1),
    ))
    .unwrap();
    assert!(store.apply(TrayUpdate {
        command: dedup,
        bitmap: None,
        fallback_name: None,
    }));
    assert_eq!(store.len(), 2);
    let vis = store.visible_icons();
    assert_eq!(vis.len(), 2);
    assert_eq!(vis[0].tooltip, "First Updated");
    assert_eq!(vis[0].icon.as_ref(), Some(&bmp));
    assert_eq!(vis[0].callback_message, 0x500);
    assert_eq!(vis[1].tooltip, "Second");

    // SetVersion updates the matching entry.
    let set_ver = parse_shelltraydata(&make_packet(
        NIM_SETVERSION,
        956,
        0x101,
        9,
        NIF_GUID,
        0,
        0,
        "",
        (0, 0),
        4,
        Some(g1),
    ))
    .unwrap();
    assert!(store.apply(TrayUpdate {
        command: set_ver,
        bitmap: None,
        fallback_name: None,
    }));
    assert_eq!(store.visible_icons()[0].version, 4);
}

#[test]
fn store_filters_hidden_and_prunes_dead_windows() {
    let mut store = TrayStore::new();
    for (hwnd, uid, tip) in [(0x101, 1, "Alive"), (0x200, 2, "Second")] {
        let cmd = parse_shelltraydata(&make_packet(
            NIM_ADD,
            956,
            hwnd,
            uid,
            NIF_TIP,
            0,
            0,
            tip,
            (0, 0),
            0,
            None,
        ))
        .unwrap();
        assert!(store.apply(TrayUpdate {
            command: cmd,
            bitmap: None,
            fallback_name: None,
        }));
    }

    let hide2 = parse_shelltraydata(&make_packet(
        NIM_MODIFY,
        956,
        0x200,
        2,
        NIF_STATE,
        0,
        0,
        "",
        (NIS_HIDDEN, NIS_HIDDEN),
        0,
        None,
    ))
    .unwrap();
    assert!(store.apply(TrayUpdate {
        command: hide2,
        bitmap: None,
        fallback_name: None,
    }));
    assert_eq!(store.len(), 2);
    assert_eq!(store.visible_icons().len(), 1);

    assert!(store.prune_dead(|hwnd| hwnd == 0x101));
    assert_eq!(store.len(), 1);
    assert!(!store.prune_dead(|hwnd| hwnd == 0x101));
}

#[test]
fn single_line_label_falls_back_to_process_name() {
    let item = TrayIconData {
        key: TrayKey { hwnd: 1, uid: 1 },
        guid: None,
        tooltip: "  \n  ".to_owned(),
        fallback_name: "AudioTool".to_owned(),
        callback_message: 0,
        version: 0,
        hidden: false,
        icon: None,
    };
    assert_eq!(item.single_line_label(), "AudioTool");
}

#[test]
fn normalize_tray_bitmap_preserves_native_small_icons_without_upscaling_or_cropping() {
    // 16×16 bitmap with intentional transparent 2px margin around a single solid center pixel.
    let mut pixels = vec![0u8; 16 * 16 * 4];
    let center = ((8 * 16 + 8) * 4) as usize;
    pixels[center..center + 4].copy_from_slice(&[10, 20, 30, 255]);

    let norm = normalize_tray_bitmap(&pixels, 16, 16).expect("valid 16×16 bitmap");
    assert_eq!(norm.width, 16);
    assert_eq!(norm.height, 16);
    assert_eq!(norm.pixels, pixels);

    // Native 32×32 and 48×48 icons also stay exact.
    for side in [20u32, 24, 32, 48] {
        let mut buf = vec![0u8; (side * side * 4) as usize];
        buf[0..4].copy_from_slice(&[200, 150, 100, 255]);
        let kept = normalize_tray_bitmap(&buf, side, side).expect("native size kept");
        assert_eq!((kept.width, kept.height), (side, side));
        assert_eq!(kept.pixels, buf);
    }

    // Fully transparent or zero-sized bitmaps are rejected.
    assert_eq!(normalize_tray_bitmap(&vec![0u8; 16 * 16 * 4], 16, 16), None);
    assert_eq!(normalize_tray_bitmap(&[], 0, 16), None);
}

#[test]
fn normalize_tray_bitmap_downscales_oversized_icons_preserving_aspect_ratio() {
    // 128×128 solid premultiplied BGRA bitmap downscales cleanly to MAX_TRAY_ICON_PX square.
    let mut big = vec![0u8; 128 * 128 * 4];
    for px in big.as_chunks_mut::<4>().0 {
        *px = [64, 128, 192, 255];
    }
    let down = normalize_tray_bitmap(&big, 128, 128).expect("downscaled 128×128");
    assert_eq!(
        (down.width, down.height),
        (MAX_TRAY_ICON_PX, MAX_TRAY_ICON_PX)
    );
    assert_eq!(
        down.pixels.len(),
        (MAX_TRAY_ICON_PX * MAX_TRAY_ICON_PX * 4) as usize
    );
    assert_eq!(&down.pixels[0..4], &[64, 128, 192, 255]);

    // Non-square 96×48 bitmap preserves 2:1 aspect ratio -> 48×24.
    let mut wide = vec![0u8; 96 * 48 * 4];
    for px in wide.as_chunks_mut::<4>().0 {
        *px = [10, 20, 30, 255];
    }
    let down_wide = normalize_tray_bitmap(&wide, 96, 48).expect("downscaled 96×48");
    assert_eq!((down_wide.width, down_wide.height), (48, 24));
}

#[test]
fn store_filters_explorer_quick_settings_guids_and_keeps_real_apps() {
    let mut store = TrayStore::new();
    let entries: &[(u32, u32, &str, Option<[u8; 16]>)] = &[
        (0x100, 1, "Speakers: 80%", Some(SHELL_VOLUME_GUID)),
        (0x100, 2, "Ethernet", Some(SHELL_NETWORK_GUID)),
        (0x100, 3, "Battery", Some(SHELL_POWER_GUID)),
        (0x150, 1, "Flash", Some(FLASH_OWN_TRAY_GUID)),
        (
            0x200,
            1,
            "Bluetooth Devices",
            Some(guid_le(
                0x1111_2222,
                0x3333,
                0x4444,
                [0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC],
            )),
        ),
        (0x300, 1, "Chat Client", None),
    ];

    for &(hwnd, uid, tip, guid) in entries {
        let flags = NIF_TIP | if guid.is_some() { NIF_GUID } else { 0 };
        let cmd = parse_shelltraydata(&make_packet(
            NIM_ADD,
            956,
            hwnd,
            uid,
            flags,
            0x401,
            0,
            tip,
            (0, 0),
            4,
            guid,
        ))
        .unwrap();
        assert!(store.apply(TrayUpdate {
            command: cmd,
            bitmap: None,
            fallback_name: None,
        }));
    }

    let visible: Vec<&str> = store
        .visible_icons()
        .into_iter()
        .map(|i| i.tooltip.as_str())
        .collect();
    assert_eq!(visible, vec!["Bluetooth Devices", "Chat Client"]);
    assert_eq!(store.visible_snapshot().len(), 2);
}
