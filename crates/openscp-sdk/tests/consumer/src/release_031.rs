#[test]
fn installation_isolation_and_write_policy_are_public_sdk_contracts() {
    use openscp_sdk::launch::{
        Error,
        process::{ProcessCandidate, ProcessScanner, ProcessState},
    };
    let root = std::env::current_dir().unwrap();
    let selected = root.join("selected");
    let other = root.join("other");
    let scanner = ProcessScanner::for_installation(&selected).unwrap();
    let candidate = |path| ProcessCandidate {
        pid: 7,
        executable: Some(path),
        started_unix_ms: Some(10),
    };
    let elsewhere = scanner.classify(&[candidate(other.join("SimCity/SimCity.exe"))]);
    assert_eq!(elsewhere.state, ProcessState::NotRunning);
    elsewhere.ensure_stopped().unwrap();
    assert!(matches!(
        scanner
            .classify(&[candidate(selected.join("SimCity/SimCity-Map.exe"))])
            .ensure_stopped(),
        Err(Error::GameRunning)
    ));
    assert!(ProcessScanner::for_executable(selected.join("SimCity-Map.exe")).is_ok());
}

#[test]
fn retail_protocol_additions_are_available_from_the_facade() {
    use openscp_sdk::protocol::{
        playlog,
        server_delta::{Limits, ObservedV4, decode_observed_v4, encode_observed_v4},
    };
    let header: Vec<u8> = [29u32, 1, 1, 0, 0]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    assert_eq!(playlog::read_v29_header(&header, 0).unwrap().sim_ticks, 0);
    let mut delivery = vec![0xdc, 0, 0, 7];
    delivery.extend(8i32.to_be_bytes());
    delivery.extend(9i32.to_be_bytes());
    assert_eq!(
        playlog::read_v29_delivery_target(&delivery)
            .unwrap()
            .unit_slot,
        8
    );
    let limits = Limits {
        max_bytes: 128,
        max_items: 1,
    };
    let block = ObservedV4 {
        stamp: 0x1_0000_0001,
        properties_be: &[],
        addons_be: &[],
        view_only_addons_be: &[],
        bytes_consumed: 0,
    };
    let wire = encode_observed_v4(&block, limits).unwrap();
    assert_eq!(
        decode_observed_v4(&wire, limits).unwrap().stamp,
        block.stamp
    );
}
