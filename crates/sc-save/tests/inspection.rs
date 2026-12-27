use sc_save::{Encoding, Error, Limits, Save, Snapshot};
use std::io::Write;

fn fixture(version: u32, map_version: u32) -> Vec<u8> {
    let mut words = vec![
        version, 12, 34, 1, 111, 222, 0xc04182e4, 1, 333, 444, 56, 78,
    ];
    if version <= 18 {
        words.push(0);
    }
    words.extend([1, map_version, 0x12345678, 4, 1, (-2i32) as u32, 3, 4]);
    if map_version == 4 {
        words.push(0);
    }
    words.push(6);
    let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_be_bytes).collect();
    bytes.extend(b"opaque units/path/runtime bytes\0\xff");
    bytes
}
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    writer.write_all(bytes).unwrap();
    writer.finish().unwrap()
}

#[test]
fn supported_versions_preserve_identity_cells_and_unknown_tail() {
    for v in [17, 18, 20] {
        for m in [3, 4] {
            let raw = fixture(v, m);
            assert_eq!(
                Save::validate_gzip(&gzip(&raw), Limits::default()).unwrap(),
                raw.len()
            );
            for input in [raw.clone(), gzip(&raw)] {
                let save = Save::parse(&input, Limits::default()).unwrap();
                assert_eq!(save.original_bytes(), input);
                assert_eq!(save.decoded_bytes(), raw);
                assert_eq!(
                    save.encoding(),
                    if input == raw {
                        Encoding::Raw
                    } else {
                        Encoding::Gzip
                    }
                );
                let view = save.inspect().unwrap();
                assert_eq!(view.header.version, v);
                assert_eq!(view.header.game_id, 12);
                assert_eq!(view.header.scripts_version, 34);
                assert_eq!(view.header.environment, 0xc04182e4);
                assert_eq!((view.header.ticks, view.header.next_uid), (56, 78));
                assert_eq!((view.header.addon_count, view.header.skill_count), (1, 1));
                assert_eq!(view.maps[0].side, 2);
                assert_eq!(view.maps[0].id, 0x12345678);
                assert_eq!(view.maps[0].values().collect::<Vec<_>>(), [1, -2, 3, 4]);
                assert_eq!(view.opaque_tail, b"opaque units/path/runtime bytes\0\xff");
            }
        }
    }
}

#[test]
fn rejects_truncation_checksums_versions_and_oversized_counts() {
    let raw = fixture(20, 4);
    let view = Snapshot::parse(&raw, Limits::default()).unwrap();
    let end = raw.len() - view.opaque_tail.len();
    for cut in 0..end {
        assert!(
            Snapshot::parse(&raw[..cut], Limits::default()).is_err(),
            "cut {cut}"
        );
    }
    let mut corrupt = raw.clone();
    corrupt[end - 1] ^= 1;
    assert!(matches!(
        Snapshot::parse(&corrupt, Limits::default()),
        Err(Error::Checksum { .. })
    ));
    for version in [0, 19, 21, u32::MAX] {
        let mut bad = raw.clone();
        bad[..4].copy_from_slice(&version.to_be_bytes());
        assert!(matches!(
            Snapshot::parse(&bad, Limits::default()),
            Err(Error::Unsupported { .. })
        ));
    }
    let mut bad = raw.clone();
    bad[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(
        Snapshot::parse(&bad, Limits::default()),
        Err(Error::Limit(_))
    ));
    let mut bad = raw;
    bad[60..64].copy_from_slice(&3u32.to_be_bytes());
    assert!(matches!(
        Snapshot::parse(&bad, Limits::default()),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn byte_map_and_cell_budgets_are_enforced() {
    let raw = fixture(20, 4);
    let defaults = Limits::default();
    for limits in [
        Limits {
            max_input_bytes: raw.len() - 1,
            ..defaults
        },
        Limits {
            max_decoded_bytes: raw.len() - 1,
            ..defaults
        },
        Limits {
            max_maps: 0,
            ..defaults
        },
        Limits {
            max_cells_per_map: 3,
            ..defaults
        },
        Limits {
            max_total_cells: 3,
            ..defaults
        },
    ] {
        assert!(matches!(Save::parse(&raw, limits), Err(Error::Limit(_))));
    }
    let packed = gzip(&raw);
    assert!(matches!(
        Save::parse(
            &packed,
            Limits {
                max_decoded_bytes: raw.len() - 1,
                ..defaults
            }
        ),
        Err(Error::Limit(_))
    ));
    assert!(
        Save::parse(
            &packed,
            Limits {
                max_decoded_bytes: raw.len(),
                ..defaults
            }
        )
        .is_ok()
    );
}

#[test]
fn gzip_crc_truncation_and_extra_members_fail() {
    let packed = gzip(&fixture(20, 4));
    for cut in 2..packed.len() {
        assert!(Save::parse(&packed[..cut], Limits::default()).is_err());
    }
    let mut bad = packed.clone();
    let n = bad.len();
    bad[n - 8] ^= 1;
    assert!(matches!(
        Save::parse(&bad, Limits::default()),
        Err(Error::Compression(_))
    ));
    for extra in [vec![0], packed.clone()] {
        let mut bad = packed.clone();
        bad.extend(extra);
        assert!(matches!(
            Save::parse(&bad, Limits::default()),
            Err(Error::Invalid(_))
        ));
    }
}

#[test]
fn total_budget_spans_maps_and_unsupported_layouts_fail_explicitly() {
    let raw = fixture(20, 4);
    let mut two = raw[..88].to_vec();
    two[48..52].copy_from_slice(&2u32.to_be_bytes());
    two.extend_from_slice(&raw[56..88]);
    two.extend_from_slice(b"tail");
    assert_eq!(
        Snapshot::parse(&two, Limits::default()).unwrap().maps.len(),
        2
    );
    assert!(matches!(
        Snapshot::parse(
            &two,
            Limits {
                max_total_cells: 7,
                ..Default::default()
            }
        ),
        Err(Error::Limit("total cells"))
    ));
    let mut legacy = fixture(18, 4);
    legacy[48..52].copy_from_slice(&1u32.to_be_bytes());
    assert!(matches!(
        Snapshot::parse(&legacy, Limits::default()),
        Err(Error::Invalid(_))
    ));
    let mut unsupported_map = raw;
    unsupported_map[52..56].copy_from_slice(&5u32.to_be_bytes());
    assert!(matches!(
        Snapshot::parse(&unsupported_map, Limits::default()),
        Err(Error::Unsupported {
            field: "EcoMap",
            value: 5
        })
    ));
}

#[test]
fn single_egb_edits_are_lossless_outside_cells_and_checksums() {
    use sc_save::edit::CellEdit;
    use std::collections::BTreeMap;
    for version in [3, 4] {
        let raw = fixture(20, version);
        for input in [raw.clone(), gzip(&raw)] {
            let save = Save::parse(&input, Default::default()).unwrap();
            let edits = BTreeMap::from([(
                0x12345678,
                vec![
                    CellEdit {
                        x: 0,
                        y: 0,
                        value: 5,
                    },
                    CellEdit {
                        x: 0,
                        y: 0,
                        value: 9,
                    },
                ],
            )]);
            let amended = save.with_map_edits(0xc04182e4, &edits).unwrap();
            assert_eq!(amended.inspect().unwrap().maps[0].values().next(), Some(9));
            assert_eq!(
                amended.inspect().unwrap().opaque_tail,
                save.inspect().unwrap().opaque_tail
            );
            let undo = BTreeMap::from([(
                0x12345678,
                vec![CellEdit {
                    x: 0,
                    y: 0,
                    value: 1,
                }],
            )]);
            assert_eq!(
                amended
                    .with_map_edits(0xc04182e4, &undo)
                    .unwrap()
                    .decoded_bytes(),
                raw
            );
            assert_eq!(
                save.with_map_edits(0xc04182e4, &BTreeMap::new())
                    .unwrap()
                    .original_bytes(),
                input
            );
            assert_eq!(save.original_bytes(), input);
            assert!(save.with_map_edits(99, &edits).is_err());
            let missing = BTreeMap::from([(99, vec![])]);
            assert!(save.with_map_edits(0xc04182e4, &missing).is_err());
            let outside = BTreeMap::from([(
                0x12345678,
                vec![CellEdit {
                    x: 2,
                    y: 0,
                    value: 1,
                }],
            )]);
            assert!(save.with_map_edits(0xc04182e4, &outside).is_err());
        }
    }
}

#[test]
fn owned_snapshot_keeps_one_raw_buffer_and_checks_gzip_boundary() {
    let mut bytes = fixture(20, 4);
    bytes.resize(256 * 1024, 0x75);
    let ptr = bytes.as_ptr();
    let save = Save::parse_owned(bytes, Limits::default()).unwrap();
    assert_eq!(save.original_bytes().as_ptr(), ptr);
    assert_eq!(save.decoded_bytes().as_ptr(), ptr);
    let mut limits = Limits {
        max_decoded_bytes: save.original_bytes().len(),
        ..Limits::default()
    };
    let packed = gzip(save.original_bytes());
    let from_gzip = Save::parse_owned(packed.clone(), limits).unwrap();
    assert_eq!(from_gzip.decoded_bytes(), save.original_bytes());
    limits.max_decoded_bytes -= 1;
    assert!(matches!(
        Save::parse_owned(packed, limits),
        Err(Error::Limit("decoded bytes"))
    ));
}

#[test]
fn block_reads_preserve_short_reads_and_one_byte_limit_sentinel() {
    use std::io::{self, Read};
    struct Short(bool);
    impl Read for Short {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if !self.0 {
                self.0 = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = out.len().min(17);
            out[..n].fill(5);
            Ok(n)
        }
    }
    for cap in [0, 3, 256 * 1024 - 1, 256 * 1024, 256 * 1024 + 1] {
        assert_eq!(
            sc_save::read_save_bytes(Short(false), cap).unwrap(),
            vec![5; cap + 1]
        );
    }
}

#[test]
fn zlib_words_cross_windows_and_reject_truncation_and_overflow() {
    use std::io::Read;
    let mut raw = vec![0; 65534];
    raw.extend([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&raw).unwrap();
    let packed = encoder.finish().unwrap();
    let max = raw.len() as u64;
    let mut r = sc_save::SaveStream::zlib(&packed[..], max);
    r.read_exact(&mut vec![0; 65534]).unwrap();
    assert_eq!(r.read_u32(false).unwrap(), 0x01020304);
    assert_eq!(r.read_u32(true).unwrap(), 0x08070605);
    assert_eq!(r.read_u32(false).unwrap(), 0x090a0b0c);
    assert_eq!(r.read(&mut [0]).unwrap(), 0);
    for (src, cap) in [(&packed[..packed.len() - 1], max), (&packed[..], max - 1)] {
        assert!(
            sc_save::SaveStream::zlib(src, cap)
                .read_to_end(&mut Vec::new())
                .is_err()
        );
    }
}

#[test]
fn validation_crosses_blocks_in_skills_maps_and_tail() {
    let mut words = vec![20u32, 12, 34, 0, 44, 16384];
    words.resize(words.len() + 32768, 0);
    words.extend([1, 2, 2, 4]);
    for side in [129, 1024] {
        words.extend([43, side * side]);
        words.extend(std::iter::repeat_n(u32::MAX, (side * side) as usize));
        words.extend([u32::MAX, 0u32.wrapping_sub(side * side)]);
    }
    let mut raw: Vec<_> = words.into_iter().flat_map(u32::to_be_bytes).collect();
    let tail = raw.len();
    raw.resize(tail + 131072, 7);
    let packed = gzip(&raw);
    let exact = Limits {
        max_input_bytes: packed.len(),
        max_decoded_bytes: raw.len(),
        ..Limits::default()
    };
    assert_eq!(Save::validate_gzip(&packed, exact).unwrap(), raw.len());
    assert_eq!(
        Save::parse(&packed, exact)
            .unwrap()
            .inspect()
            .unwrap()
            .opaque_tail,
        &raw[tail..]
    );
    for limits in [
        Limits {
            max_input_bytes: packed.len() - 1,
            ..exact
        },
        Limits {
            max_decoded_bytes: raw.len() - 1,
            ..exact
        },
        Limits {
            max_decoded_bytes: tail - 1,
            ..exact
        },
        Limits {
            max_total_cells: 1024 * 1024,
            ..exact
        },
        Limits {
            max_maps: 1,
            ..exact
        },
        Limits {
            max_cells_per_map: 16384,
            ..exact
        },
    ] {
        assert!(Save::validate_gzip(&packed, limits).is_err());
        assert!(Save::parse(&packed, limits).is_err());
    }
    raw[tail - 1] ^= 1;
    assert!(matches!(
        Save::validate_gzip(&gzip(&raw), Limits::default()),
        Err(Error::Checksum { id: 43 })
    ));
}

#[test]
fn validation_consumes_crc_size_and_rejects_extra_members() {
    let raw = fixture(20, 4);
    let packed = gzip(&raw);
    let limits = Limits {
        max_decoded_bytes: raw.len(),
        ..Limits::default()
    };
    for i in 0..packed.len() {
        assert!(Save::validate_gzip(&packed[..i], limits).is_err());
    }
    for i in packed.len() - 8..packed.len() {
        let mut bad = packed.clone();
        bad[i] ^= 1;
        assert!(Save::validate_gzip(&bad, limits).is_err());
    }
    for extra in [vec![0], packed.clone()] {
        assert!(Save::validate_gzip(&[packed.clone(), extra].concat(), limits).is_err());
    }
    assert!(Save::validate_gzip(&raw, limits).is_err());
    let mut bad = raw;
    bad[..4].copy_from_slice(&19u32.to_be_bytes());
    assert!(Save::validate_gzip(&gzip(&bad), limits).is_err());
}
