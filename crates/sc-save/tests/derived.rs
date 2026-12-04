use sc_save::{Save, inspection::ClockPeriod};

#[test]
fn retail_day_clock_matches_existing_runtime_log_observations() {
    use sc_save::inspection::{DayClock, RETAIL_DAY_CLOCK};
    // Real first samples from school-{9am,3pm-6pm,5am-7am-final}-watch-20261023.
    // Logs include interpolation within the tick (one tick = one game minute).
    // A saved integer tick resolves the start of that minute.
    for (tick, fraction) in [
        (46198, 0.373881071805954),
        (46552, 0.6197717785835266),
        (47420, 0.22272005677223206),
    ] {
        let clock = RETAIL_DAY_CLOCK.at_tick(tick).unwrap();
        assert!((clock.seconds - fraction * 86400.0).abs() < 60.0);
    }
    let clock = RETAIL_DAY_CLOCK.at_tick(26380).unwrap();
    assert_eq!((clock.hour, clock.minute, clock.second), (14, 40, 0));
    let clock = RETAIL_DAY_CLOCK.at_tick(0).unwrap();
    assert_eq!((clock.hour, clock.minute, clock.second), (7, 0, 0));
    let midnight = DayClock {
        inverse_length: 1.0 / 1440.0,
        phase: 0.0,
    }
    .at_tick(1440)
    .unwrap();
    assert_eq!((midnight.hour, midnight.minute, midnight.second), (0, 0, 0));
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(
            DayClock {
                inverse_length: invalid,
                phase: 0.0
            }
            .at_tick(1)
            .is_err()
        );
    }
    assert!(
        DayClock {
            inverse_length: 1.0,
            phase: f64::NAN
        }
        .at_tick(1)
        .is_err()
    );
}
#[test]
fn resource_totals_preserve_signed_cells_and_missing_layers() {
    let mut bytes: Vec<u8> = [
        20u32,
        1,
        1,
        0,
        1,
        0,
        12,
        10,
        1,
        4,
        0xD779C976,
        4,
        0,
        5,
        u32::MAX,
        10,
    ]
    .into_iter()
    .flat_map(u32::to_be_bytes)
    .collect();
    bytes.extend_from_slice(&14i64.to_be_bytes());
    let save = Save::parse(&bytes, Default::default()).unwrap();
    let view = save.inspect().unwrap();
    let grids = view.resource_grids();
    assert_eq!(grids.len(), 1);
    let g = &grids[0];
    assert_eq!(
        (g.side, g.cells, g.positive_cells, g.negative_cells),
        (2, 4, 2, 1)
    );
    assert_eq!(
        (g.signed_total, g.positive_total, g.minimum, g.maximum),
        (14, 15, -1, 10)
    );
    assert_eq!(save.original_bytes(), bytes);
}
#[test]
fn clock_uses_explicit_period_and_never_claims_wall_time() {
    let clock = ClockPeriod {
        ticks_per_second: 2.0,
        period_seconds: 720.0,
        phase: 7.0 / 24.0,
    };
    let t = clock.at_tick(26380).unwrap();
    assert_eq!(t.elapsed_seconds, 13190.0);
    assert_eq!(t.elapsed_periods, 18);
    assert!((t.fraction_of_period * 24.0 - 14.6666666667).abs() < 1e-8);
    assert!((clock.at_tick(0).unwrap().fraction_of_period * 24.0 - 7.0).abs() < 1e-10);
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(
            ClockPeriod {
                ticks_per_second: invalid,
                ..clock
            }
            .at_tick(1)
            .is_err()
        );
        assert!(
            ClockPeriod {
                period_seconds: invalid,
                ..clock
            }
            .at_tick(1)
            .is_err()
        );
    }
}
