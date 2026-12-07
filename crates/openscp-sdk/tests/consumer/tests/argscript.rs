#![cfg(feature = "argscript")]

#[test]
fn downstream_can_use_the_sdk_frontend() {
    use openscp_sdk::argscript::{Kind, split_arguments};
    let args = split_arguments("command (a b) -flag -1").unwrap();
    assert_eq!(args[1].value, "a b");
    assert_eq!(args[2].kind, Kind::Option);
    assert_eq!(args[3].kind, Kind::Word);
}
