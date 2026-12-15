use super::*;

#[test]
fn an_app_that_started_and_has_not_stopped_is_in_use() {
    assert!(in_use(Some(133_000_000_000_000_000), Some(0)));
    assert!(in_use(Some(133_000_000_000_000_000), None));
}

#[test]
fn a_finished_or_never_started_use_is_not() {
    assert!(!in_use(
        Some(133_000_000_000_000_000),
        Some(133_000_000_100_000_000)
    ));
    assert!(!in_use(Some(0), Some(0)));
    assert!(!in_use(None, None));
}

#[test]
fn any_entry_in_use_lights_the_dot() {
    let idle = [(Some(5), Some(9)), (None, None)];
    assert!(!any_in_use(idle));
    let live = [(Some(5), Some(9)), (Some(7), Some(0))];
    assert!(any_in_use(live));
}

#[test]
fn nothing_shows_until_something_is_in_use() {
    assert!(!Privacy::default().any());
    assert!(
        Privacy {
            mic: true,
            camera: false
        }
        .any()
    );
}

#[test]
fn both_sensors_are_read_from_the_current_user_store() {
    assert_eq!(SENSORS, ["microphone", "webcam"]);
    assert!(STORE.ends_with(r"CapabilityAccessManager\ConsentStore"));
}
