//! Check exported retail v29 header bytes through the SDK, without action data.
//! Usage: playlog_header_check <observation.jsonl>
use openscp_sdk::protocol::playlog::{HeaderError, read_v29_action_header, read_v29_header};
use std::io::{BufRead, BufReader, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("observation path required")?;
    let input = std::fs::File::open(path)?.take(1 << 20);
    let mut checked = 0;
    for line in BufReader::new(input).lines() {
        let row: serde_json::Value = serde_json::from_str(&line?)?;
        let Some(hex) = row.get("v29_header_hex").and_then(|value| value.as_str()) else {
            continue;
        };
        if hex.len() > 2 * (20 + 256 * 8) || hex.len() % 2 != 0 || !hex.is_ascii() {
            return Err("invalid header hex size".into());
        }
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|offset| u8::from_str_radix(&hex[offset..offset + 2], 16))
            .collect::<Result<_, _>>()?;
        let parsed = read_v29_header(&bytes, 256)?;
        let count = parsed.addon_ids_be.len() / 4;
        assert_eq!(Some(count as u64), row["v29_addon_count"].as_u64());
        assert!(parsed.actions.is_empty());
        for end in 0..bytes.len() {
            assert_eq!(
                read_v29_header(&bytes[..end], 256),
                Err(HeaderError::Truncated)
            );
        }
        if count > 0 {
            assert_eq!(
                read_v29_header(&bytes, count - 1),
                Err(HeaderError::AddonLimitExceeded)
            );
        }
        println!(
            "verified v29 header bytes={} addons={} action_bytes=0",
            bytes.len(),
            count
        );
        if let Some(action_hex) = row
            .get("v29_first_action_header_hex")
            .and_then(|v| v.as_str())
        {
            if action_hex.len() > 24 || action_hex.len() % 2 != 0 || !action_hex.is_ascii() {
                return Err("invalid action header hex".into());
            }
            let action: Vec<u8> = (0..action_hex.len())
                .step_by(2)
                .map(|n| u8::from_str_radix(&action_hex[n..n + 2], 16))
                .collect::<Result<_, _>>()?;
            let parsed = read_v29_action_header(&action)?;
            assert_eq!(Some(parsed.id as u64), row["v29_first_action_id"].as_u64());
            assert_eq!(parsed.bytes_consumed, action.len());
            for end in 0..action.len() {
                assert!(read_v29_action_header(&action[..end]).is_err());
            }
            println!(
                "verified first action id={} header_bytes={}",
                parsed.id, parsed.bytes_consumed
            );
            if matches!(parsed.id, 0 | 23 | 34) {
                let prefix = openscp_sdk::protocol::playlog::read_v29_known_prefix(&action, 1)?;
                assert_eq!(prefix.actions.len(), 1);
                assert_eq!(prefix.bytes_consumed, action.len());
                println!("verified single known action prefix id={}", parsed.id);
            }
        }
        checked += 1;
        if let Some(hex) = row.get("v29_known_prefix_hex").and_then(|v| v.as_str()) {
            if hex.len() > 8192 || hex.len() % 2 != 0 || !hex.is_ascii() {
                return Err("invalid action prefix size".into());
            }
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|n| u8::from_str_radix(&hex[n..n + 2], 16))
                .collect::<Result<_, _>>()?;
            // Historical observers saved only the stopping action's header.
            // ID 28 now needs a payload: validate the earlier complete prefix
            // and its separate header, never invent the missing target bytes.
            if row["v29_prefix_stop_id"].as_u64() == Some(28) {
                let mut candidates = Vec::new();
                for width in [4usize, 8, 12] {
                    if bytes.len() < width {
                        continue;
                    }
                    let cut = bytes.len() - width;
                    let Ok(stop) =
                        openscp_sdk::protocol::playlog::read_v29_action_header(&bytes[cut..])
                    else {
                        continue;
                    };
                    if stop.id != 28 || stop.bytes_consumed != width {
                        continue;
                    }
                    let Ok(prefix) =
                        openscp_sdk::protocol::playlog::read_v29_known_prefix(&bytes[..cut], 64)
                    else {
                        continue;
                    };
                    if prefix.stop == openscp_sdk::protocol::playlog::PrefixStop::EndOfInput {
                        candidates.push(prefix);
                    }
                }
                if candidates.len() != 1 {
                    return Err("ambiguous historical ID28 stop boundary".into());
                }
                println!(
                    "verified historical prefix consumed={} then ID28 header only (target not captured)",
                    candidates[0].bytes_consumed
                );
                continue;
            }
            let prefix = openscp_sdk::protocol::playlog::read_v29_known_prefix(&bytes, 64)?;
            let mut counts = std::collections::BTreeMap::new();
            let mut offset = 0;
            let mut first_delivery = None;
            for action in &prefix.actions {
                *counts.entry(action.header.id).or_insert(0usize) += 1;
                if action.header.id == 28 && first_delivery.is_none() {
                    let target =
                        openscp_sdk::protocol::playlog::read_v29_delivery_target(&bytes[offset..])?;
                    first_delivery =
                        Some((target.header.data1, target.unit_slot, target.sink_index));
                }
                let one =
                    openscp_sdk::protocol::playlog::read_v29_known_prefix(&bytes[offset..], 1)?;
                assert_eq!(one.actions.len(), 1);
                offset += one.bytes_consumed;
            }
            assert_eq!(offset, prefix.bytes_consumed);
            println!(
                "action counts={counts:?} first_delivery(transaction,unit,sink)={first_delivery:?}"
            );
            let Some(expected) = row["v29_prefix_stop_id"].as_u64() else {
                assert_eq!(
                    row["v29_prefix_stop_reason"].as_str(),
                    Some("bounded_preview")
                );
                assert_eq!(
                    prefix.stop,
                    openscp_sdk::protocol::playlog::PrefixStop::EndOfInput
                );
                assert_eq!(prefix.bytes_consumed, bytes.len());
                println!(
                    "verified bounded prefix actions={} consumed={} (not full log)",
                    prefix.actions.len(),
                    prefix.bytes_consumed
                );
                continue;
            };
            // Previously recorded stop IDs can become supported as the
            // decoder grows. Such records validate only this bounded prefix.
            if matches!(expected, 0 | 23 | 34) {
                assert_eq!(
                    prefix.stop,
                    openscp_sdk::protocol::playlog::PrefixStop::EndOfInput
                );
                assert_eq!(prefix.bytes_consumed, bytes.len());
            } else {
                assert_eq!(
                    prefix.stop,
                    openscp_sdk::protocol::playlog::PrefixStop::UnsupportedAction(expected as u8)
                );
                assert!(prefix.bytes_consumed < bytes.len());
            }
            println!(
                "verified known actions={} consumed={} recorded_stop_id={expected}",
                prefix.actions.len(),
                prefix.bytes_consumed
            );
        }
    }
    if checked == 0 {
        return Err("no v29 headers observed".into());
    }
    println!("PASS: {checked} retail header(s)");
    Ok(())
}
