use super::*;

const WIFI_ON: Radio = Radio {
    kind: Kind::Wifi,
    on: true,
    can_set: true,
};
const BT_LOCKED: Radio = Radio {
    kind: Kind::Bluetooth,
    on: false,
    can_set: false,
};

#[test]
fn switches_have_fixed_ids_that_map_back() {
    for k in Kind::ALL {
        assert_eq!(Kind::of_toggle(k.toggle_id()), Some(k));
    }
    assert_eq!(Kind::of_toggle(1), None);
}

#[test]
fn settable_radios_get_a_switch_and_the_rest_a_plain_line() {
    assert_eq!(
        lines(&[Some(WIFI_ON), Some(BT_LOCKED)]),
        vec![
            Line::Switch(WIFI, "Wi-Fi", true),
            Line::Fixed("Bluetooth", "Off"),
        ]
    );
    assert_eq!(lines(&[None, None]), Vec::<Line>::new());
}

#[test]
fn a_click_flips_only_a_settable_radio() {
    let radios = [Some(WIFI_ON), Some(BT_LOCKED)];
    assert_eq!(flip(&radios, WIFI), Some((Kind::Wifi, false)));
    assert_eq!(flip(&radios, BLUETOOTH), None);
    assert_eq!(flip(&[None, None], WIFI), None);
}
