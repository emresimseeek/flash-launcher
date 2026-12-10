use super::*;

#[test]
fn action_ids_read_only_their_own_shape() {
    assert_eq!(ActionId::parse("a1"), Some(ActionId(1)));
    assert_eq!(ActionId::parse("a9007199254740991"), Some(ActionId(MAX_ID)));
    for bad in [
        "a0",
        "a",
        "a01",
        "b1",
        "a1x",
        "a9007199254740992",
        "1",
        "a-1",
    ] {
        assert_eq!(ActionId::parse(bad), None, "{bad}");
    }
    assert_eq!(ActionId(7).to_string(), "a7");
}

#[test]
fn wire_ids_refuse_what_javascript_cannot_hold() {
    fn read(s: &str) -> Result<WireId<'_>, serde_json::Error> {
        serde_json::from_str(s)
    }
    assert_eq!(read("9007199254740991").ok(), Some(WireId::Number(MAX_ID)));
    assert!(read("9007199254740992").is_err());
    assert!(read("18446744073709551615").is_err());
    assert!(read("-1").is_err());
    assert!(read("1.5").is_err());
    assert!(read("1e3").is_err());
    assert!(read("null").is_err());
    assert!(read("true").is_err());
    assert_eq!(read("\"x\"").ok(), Some(WireId::Text("x".into())));
}

#[test]
fn request_ids_round_trip() {
    for id in [
        RequestId::Start,
        RequestId::Query(42),
        RequestId::Action(ActionId(3)),
    ] {
        let text = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<RequestId>(&text).unwrap(), id);
    }
    assert!(serde_json::from_str::<RequestId>("\"other\"").is_err());
}
