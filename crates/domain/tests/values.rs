use koris_domain::api::{Compare, RequestOp, WatchCreateRequest, WatchRequest};
use serde_json::{from_value, json, to_value};

#[test]
fn filters_validate_names_and_numbers() {
    let req: WatchCreateRequest = from_value(json!({"filters":["NOPUT",1]})).unwrap();
    assert_eq!(
        to_value(req).unwrap()["filters"],
        json!(["NOPUT", "NODELETE"])
    );
    for bad in [json!(2), json!("DROP"), json!(true)] {
        assert!(from_value::<WatchCreateRequest>(json!({"filters":[bad]})).is_err());
    }
}

#[test]
fn multiple_operations_or_comparison_values_are_rejected() {
    assert!(from_value::<RequestOp>(json!({"request_put":{},"request_range":{}})).is_err());
    assert!(from_value::<WatchRequest>(json!({"create_request":{},"cancel_request":{}})).is_err());
    assert!(from_value::<Compare>(json!({"version":"0","value":"YQ=="})).is_err());
}

#[test]
fn preserve_zero_compare_and_empty_value() {
    for value in [json!({"version":"0"}), json!({"target":"VALUE","value":""})] {
        let req: Compare = from_value(value.clone()).unwrap();
        assert_eq!(to_value(req).unwrap(), value);
    }
}
