use super::load;

#[test]
fn a_misplaced_expect_key_is_refused() {
    let json = r#"{
            "format": 1,
            "area": "search",
            "scenarios": [{
                "name": "search.bad_expect",
                "doc": "misplaced expect key",
                "steps": [{
                    "op": "search",
                    "text": "a",
                    "expect": { "roots": [] }
                }]
            }]
        }"#;
    let err = load(json, "inline.json").unwrap_err();
    assert!(err.contains("takes no expect.roots"), "{err}");
}

#[test]
fn expect_status_loads_on_a_search_step() {
    let json = r#"{
            "format": 1,
            "area": "search",
            "scenarios": [{
                "name": "search.status_ok",
                "doc": "status is accepted on every op",
                "steps": [{
                    "op": "search",
                    "text": "a",
                    "expect": { "status": "ok" }
                }]
            }]
        }"#;
    load(json, "inline.json").unwrap();
}
