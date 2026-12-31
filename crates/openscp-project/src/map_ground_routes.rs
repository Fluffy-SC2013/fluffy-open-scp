//! Resolve opt-in ground, bridge and tunnel lanes against the packaged height grid.
//! Old documents keep authored Z; new lanes explicitly opt in.
use super::map_editor::{Draft, Route};
use sc_map::transport::{
    HIGHWAY_BRIDGE, HIGHWAY_GROUND, HIGHWAY_TUNNEL, RAIL_GROUND, RAIL_TRESTLE, RAIL_TUNNEL,
    SHIPPING_MAIN, SHIPPING_SHORE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpanKind {
    Ground,
    Bridge,
    Tunnel,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompiledSpan {
    pub kind: SpanKind,
    pub entry_id: u32,
    pub vertices: Vec<[f32; 3]>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct CompiledRoute {
    pub route: Route,
    pub spans: Vec<CompiledSpan>,
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v }
}

#[inline]
fn clean_pt(p: [f32; 3]) -> [f32; 3] {
    [clean_f32(p[0]), clean_f32(p[1]), clean_f32(p[2])]
}

#[inline]
fn smootherstep(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (10.0 - 15.0 * u + 6.0 * u * u)
}

pub(crate) fn sample_height(draft: &Draft, heights: &[u16], side: usize, x: f32, y: f32) -> f32 {
    let grid = |v: f32| {
        ((f64::from(v) / draft.side_meters + 0.5) * side as f64).clamp(0.0, (side - 1) as f64)
    };
    let (gx, gy) = (grid(x), grid(y));
    let (ix, iy) = (gx.floor() as usize, gy.floor() as usize);
    let rpm = super::map_editor_terrain::raw_per_meter(draft);
    let at = |cx: usize, cy: usize| {
        f64::from(heights[cy.min(side - 1) * side + cx.min(side - 1)]) / rpm - 1024.0
    };
    let (tx, ty) = (gx - ix as f64, gy - iy as f64);
    ((at(ix, iy) * (1.0 - tx) + at(ix + 1, iy) * tx) * (1.0 - ty)
        + (at(ix, iy + 1) * (1.0 - tx) + at(ix + 1, iy + 1) * tx) * ty) as f32
}

fn base_entry_id(kind: &str) -> Option<u32> {
    match kind {
        "highway" | "road" => Some(HIGHWAY_GROUND),
        "rail" => Some(RAIL_GROUND),
        "shipping" => Some(SHIPPING_MAIN),
        "shore" => Some(SHIPPING_SHORE),
        _ => None,
    }
}

fn span_entry_id(route_kind: &str, span: SpanKind) -> u32 {
    match (route_kind, span) {
        ("rail", SpanKind::Ground) => RAIL_GROUND,
        // Use RAIL_TRESTLE (0x5509DDA9), which carries repeating 20 m bents and
        // extendable vertical columns to terrain/seabed (unlike arch 0x6F140E38).
        ("rail", SpanKind::Bridge) => RAIL_TRESTLE,
        ("rail", SpanKind::Tunnel) => RAIL_TUNNEL,
        (_, SpanKind::Ground) => HIGHWAY_GROUND,
        (_, SpanKind::Bridge) => HIGHWAY_BRIDGE,
        (_, SpanKind::Tunnel) => HIGHWAY_TUNNEL,
    }
}

fn border_distance_xy(draft: &Draft, x: f32, y: f32) -> f32 {
    let half = (draft.side_meters / 2.0) as f32;
    let region_d = (x.abs() - half).abs().min((y.abs() - half).abs());
    if draft.cities.is_empty() {
        return region_d;
    }
    draft
        .cities
        .iter()
        .map(|city| {
            let (w, h) = city.extent();
            let hw = (w / 2.0) as f32;
            let hh = (h / 2.0) as f32;
            let lx = (x - city.x as f32).abs();
            let ly = (y - city.y as f32).abs();
            let dx = if ly <= hh + 64.0 {
                (lx - hw).abs()
            } else {
                (lx - hw).max(0.0).hypot((ly - hh).max(0.0))
            };
            let dy = if lx <= hw + 64.0 {
                (ly - hh).abs()
            } else {
                (lx - hw).max(0.0).hypot((ly - hh).max(0.0))
            };
            dx.min(dy)
        })
        .fold(region_d, f32::min)
}

#[derive(Clone, Copy)]
struct ProfileParams {
    g_struct: f32,
    g_ground_max: f32,
    lat_half: f32,
    bridge_water_clearance: f32,
    max_ground_cut: f32,
    max_ground_fill: f32,
    tunnel_enter_cover: f32,
    tunnel_portal_cover: f32,
    target_ground_chord: f32,
    target_struct_chord: f32,
    min_chord: f32,
}

fn params_for(kind: &str) -> ProfileParams {
    if kind == "rail" {
        ProfileParams {
            g_struct: 0.032,
            // Retail Cape Trinity ground rail (0x7B7A0394) climbs 16-17% natural hillsides directly on ground.
            g_ground_max: 0.18,
            lat_half: 6.0,
            bridge_water_clearance: 9.0,
            max_ground_cut: 4.5,
            max_ground_fill: 5.5,
            tunnel_enter_cover: 12.0,
            tunnel_portal_cover: 5.5,
            target_ground_chord: 128.0,
            target_struct_chord: 96.0,
            min_chord: 64.0,
        }
    } else {
        ProfileParams {
            g_struct: 0.058,
            g_ground_max: 0.16,
            lat_half: 14.0,
            bridge_water_clearance: 10.0,
            max_ground_cut: 6.0,
            max_ground_fill: 6.0,
            tunnel_enter_cover: 14.0,
            tunnel_portal_cover: 6.0,
            target_ground_chord: 160.0,
            target_struct_chord: 112.0,
            min_chord: 64.0,
        }
    }
}

fn decimate_span_indices(
    xy: &[[f32; 2]],
    z: &[f32],
    k0: usize,
    k1: usize,
    ds: f32,
    target_chord: f32,
    min_chord: f32,
) -> Vec<usize> {
    if k1 <= k0 + 1 {
        return vec![k0, k1];
    }
    let mut keep = vec![false; k1 - k0 + 1];
    keep[0] = true;
    keep[k1 - k0] = true;

    fn split_recursive(
        xy: &[[f32; 2]],
        z: &[f32],
        base: usize,
        a: usize,
        b: usize,
        ds: f32,
        target_chord: f32,
        min_chord: f32,
        keep: &mut [bool],
    ) {
        let chord_s = (b - a) as f32 * ds;
        if b <= a + 1 || chord_s < 2.0 * min_chord {
            return;
        }
        let (ax, ay, az) = (xy[a][0], xy[a][1], z[a]);
        let (bx, by, bz) = (xy[b][0], xy[b][1], z[b]);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let len = len2.sqrt();

        let min_step = ((min_chord / ds).ceil() as usize).max(1);
        if a + min_step > b.saturating_sub(min_step) {
            return;
        }

        let mut worst_score = 0.0f32;
        let mut worst_xy = 0.0f32;
        let mut worst_z = 0.0f32;
        let mut best_m = (a + b) / 2;

        for m in (a + min_step)..=(b - min_step) {
            let t = (m - a) as f32 / (b - a) as f32;
            let (px, py, pz) = (xy[m][0], xy[m][1], z[m]);
            let cross = ((px - ax) * dy - (py - ay) * dx).abs() / len;
            let dz = (pz - (az + t * (bz - az))).abs();
            let score = cross + 3.0 * dz;
            if score > worst_score {
                worst_score = score;
                worst_xy = cross;
                worst_z = dz;
                best_m = m;
            }
        }

        if chord_s > target_chord || worst_xy > 1.5 || worst_z > 0.35 {
            let split_at = if worst_score > 0.05 { best_m } else { (a + b) / 2 };
            keep[split_at - base] = true;
            split_recursive(xy, z, base, a, split_at, ds, target_chord, min_chord, keep);
            split_recursive(xy, z, base, split_at, b, ds, target_chord, min_chord, keep);
        }
    }

    split_recursive(xy, z, k0, k0, k1, ds, target_chord, min_chord, &mut keep);
    keep.into_iter()
        .enumerate()
        .filter_map(|(off, flag)| flag.then_some(k0 + off))
        .collect()
}

fn solve_highway_or_rail(
    draft: &Draft,
    heights: &[u16],
    side: usize,
    route_kind: &str,
    xy_poly: &[[f32; 3]],
    total_budget_used: usize,
) -> Result<Vec<CompiledSpan>, String> {
    let mut cum = Vec::with_capacity(xy_poly.len());
    cum.push(0.0f32);
    for pair in xy_poly.windows(2) {
        let d = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
        cum.push(cum.last().unwrap() + d);
    }
    let length = *cum.last().unwrap();
    let n_stations = ((length / 8.0).ceil() as usize).max(6);
    if n_stations > 65535 || total_budget_used + n_stations + 1 > 65536 {
        return Err("map.routes.limitExceeded".into());
    }
    let ds = length / n_stations as f32;
    let p = params_for(route_kind);
    let sea = draft.sea_level as f32;

    let sample_xy_at = |at_s: f32| -> ([f32; 2], [f32; 2]) {
        let j = cum.partition_point(|&d| d < at_s).clamp(1, xy_poly.len() - 1);
        let seg_len = (cum[j] - cum[j - 1]).max(1e-5);
        let t = ((at_s - cum[j - 1]) / seg_len).clamp(0.0, 1.0);
        let (a, b) = (xy_poly[j - 1], xy_poly[j]);
        let pos = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let norm = dx.hypot(dy).max(1e-5);
        (pos, [dx / norm, dy / norm])
    };

    let mut xy = Vec::with_capacity(n_stations + 1);
    let mut t_center = Vec::with_capacity(n_stations + 1);
    let mut t_min = Vec::with_capacity(n_stations + 1);
    let mut t_max = Vec::with_capacity(n_stations + 1);

    let half_map = (draft.side_meters / 2.0) as f32;
    for k in 0..=n_stations {
        let (pos, tan) = if k == 0 {
            let (_, tan) = sample_xy_at(0.0);
            ([xy_poly[0][0], xy_poly[0][1]], tan)
        } else if k == n_stations {
            let last = *xy_poly.last().unwrap();
            let (_, tan) = sample_xy_at(length);
            ([last[0], last[1]], tan)
        } else {
            sample_xy_at(k as f32 * ds)
        };
        let nrm = [-tan[1], tan[0]];
        let hc = sample_height(draft, heights, side, pos[0], pos[1]);
        let mut lo = hc;
        let mut hi = hc;
        for frac in [-1.0f32, -0.5, 0.5, 1.0] {
            let sx = (pos[0] + nrm[0] * p.lat_half * frac).clamp(-half_map, half_map);
            let sy = (pos[1] + nrm[1] * p.lat_half * frac).clamp(-half_map, half_map);
            let h = sample_height(draft, heights, side, sx, sy);
            lo = lo.min(h);
            hi = hi.max(h);
        }
        xy.push(pos);
        t_center.push(hc);
        t_min.push(lo);
        t_max.push(hi);
    }

    // Reserve ground approach zones at CityBox border portals and dry interior terminals
    // so Road/Rail Portals and dead-end spurs always seat flush on dry ground.
    let start_on_border = border_distance_xy(draft, xy[0][0], xy[0][1]) <= 64.0;
    let end_on_border = border_distance_xy(draft, xy[n_stations][0], xy[n_stations][1]) <= 64.0;
    let border_guard = if length >= 400.0 {
        ((160.0 / ds).ceil() as usize).min(n_stations / 3)
    } else if length >= 192.0 {
        ((80.0 / ds).ceil() as usize).min(n_stations / 3)
    } else {
        0
    };
    let interior_guard = if length >= 192.0 {
        ((48.0 / ds).ceil() as usize).min(n_stations / 4)
    } else {
        0
    };
    let start_dry_terminal = !start_on_border && t_center[0] > sea + 1.0;
    let end_dry_terminal = !end_on_border && t_center[n_stations] > sea + 1.0;
    let is_guarded = |k: usize| -> bool {
        (start_on_border && k <= border_guard)
            || (end_on_border && k + border_guard >= n_stations)
            || (start_dry_terminal && k <= interior_guard)
            || (end_dry_terminal && k + interior_guard >= n_stations)
    };

    // Actual water crossing requires centerline at/below waterline (+0.25 m shoreline margin)
    // or footprint dipping below sea (+0.05 m), never dry land hillsides or plateaus.
    let wet: Vec<bool> = (0..=n_stations)
        .map(|k| !is_guarded(k) && (t_center[k] <= sea + 0.25 || t_min[k] <= sea + 0.05))
        .collect();

    // Propagate bridge deck clearance cone ONLY from actual water crossings (`wet[k]`),
    // never from high dry plateaus! If there is no water crossing, `lo_water` stays -INF.
    let mut lo_water: Vec<f32> = (0..=n_stations)
        .map(|k| {
            if wet[k] {
                sea + p.bridge_water_clearance
            } else {
                f32::NEG_INFINITY
            }
        })
        .collect();
    for idx in 1..=n_stations {
        lo_water[idx] = lo_water[idx].max(lo_water[idx - 1] - p.g_struct * ds);
    }
    for idx in (0..n_stations).rev() {
        lo_water[idx] = lo_water[idx].max(lo_water[idx + 1] - p.g_struct * ds);
    }

    let mut span = vec![SpanKind::Ground; n_stations + 1];

    // 1. Water crossings -> Bridge, dilated by 3 stations (24 m) onto dry banks, plus
    //    low-shore bridge approach ramps directly driven by `lo_water` (never dry hills!).
    let bank_pad = 3usize;
    for k in 0..=n_stations {
        if wet[k] {
            let a = k.saturating_sub(bank_pad);
            let b = (k + bank_pad).min(n_stations);
            for idx in a..=b {
                if !is_guarded(idx) {
                    span[idx] = SpanKind::Bridge;
                }
            }
        }
    }
    for idx in 0..=n_stations {
        if !is_guarded(idx)
            && lo_water[idx].is_finite()
            && lo_water[idx] - t_center[idx] > p.max_ground_fill
        {
            span[idx] = SpanKind::Bridge;
        }
    }

    // 2. Mountain ridges -> Tunnel where grade-limited chord across a two-sided ridge leaves deep overburden.
    let mut z_ground_climb: Vec<f32> = (0..=n_stations)
        .map(|k| {
            if wet[k] {
                sea + p.bridge_water_clearance
            } else {
                t_center[k].max(sea + 2.5)
            }
        })
        .collect();
    for k in 1..=n_stations {
        z_ground_climb[k] = z_ground_climb[k].min(z_ground_climb[k - 1] + p.g_struct * ds);
    }
    for k in (0..n_stations).rev() {
        z_ground_climb[k] = z_ground_climb[k].min(z_ground_climb[k + 1] + p.g_struct * ds);
    }
    // Also detect broad steep-sided ridges via a half-grade regional baseline.
    let mut z_valley = z_ground_climb.clone();
    for k in 1..=n_stations {
        z_valley[k] = z_valley[k].min(z_valley[k - 1] + 0.45 * p.g_struct * ds);
    }
    for k in (0..n_stations).rev() {
        z_valley[k] = z_valley[k].min(z_valley[k + 1] + 0.45 * p.g_struct * ds);
    }

    let tunnel_seed: Vec<bool> = (0..=n_stations)
        .map(|k| {
            !is_guarded(k)
                && span[k] == SpanKind::Ground
                && t_min[k] >= sea + 2.0
                && (t_max[k] - z_ground_climb[k] >= p.tunnel_enter_cover
                    || t_max[k] - z_valley[k] >= p.tunnel_enter_cover + 8.0)
        })
        .collect();

    let min_tunnel_stations = ((80.0 / ds).ceil() as usize).max(4);
    let mut k = 0usize;
    while k <= n_stations {
        if !tunnel_seed[k] {
            k += 1;
            continue;
        }
        let mut s_end = k;
        while s_end + 1 <= n_stations && tunnel_seed[s_end + 1] {
            s_end += 1;
        }
        // Walk outward down both hillsides to where the bore chord emerges at portal cover.
        let mut p_in = k;
        while p_in > 0
            && !is_guarded(p_in - 1)
            && span[p_in - 1] == SpanKind::Ground
            && t_min[p_in - 1] >= sea + 2.0
            && t_max[p_in] - z_valley[p_in] >= p.tunnel_portal_cover
        {
            p_in -= 1;
        }
        let mut p_out = s_end;
        while p_out + 1 <= n_stations
            && !is_guarded(p_out + 1)
            && span[p_out + 1] == SpanKind::Ground
            && t_min[p_out + 1] >= sea + 2.0
            && t_max[p_out] - z_valley[p_out] >= p.tunnel_portal_cover
        {
            p_out += 1;
        }
        if p_out - p_in >= min_tunnel_stations {
            let z_in = t_center[p_in].max(sea + 3.0);
            let z_out = t_center[p_out].max(sea + 3.0);
            let bore_len = ((p_out - p_in) as f32 * ds).max(ds);
            if ((z_out - z_in).abs() / bore_len) <= p.g_struct * 1.15 {
                let mut peak_cover = 0.0f32;
                let mut valid = true;
                for m in (p_in + 1)..p_out {
                    let frac = (m - p_in) as f32 / (p_out - p_in) as f32;
                    let zb = z_in + frac * (z_out - z_in);
                    let cov = t_max[m] - zb;
                    peak_cover = peak_cover.max(cov);
                    if zb < sea + 2.5 || (m > p_in + 1 && m + 1 < p_out && cov < 2.0) {
                        valid = false;
                        break;
                    }
                }
                if valid && peak_cover >= p.tunnel_enter_cover * 0.85 {
                    for slot in &mut span[p_in..=p_out] {
                        *slot = SpanKind::Tunnel;
                    }
                }
            }
        }
        k = s_end + 1;
    }

    // 3. Minimum span lengths and narrow sandbar/gap hysteresis merging.
    let merge_gap = ((96.0 / ds).round() as usize).max(4);
    for target in [SpanKind::Bridge, SpanKind::Tunnel] {
        let mut i = 0usize;
        while i <= n_stations {
            if span[i] != target {
                i += 1;
                continue;
            }
            let mut end = i;
            while end + 1 <= n_stations && span[end + 1] == target {
                end += 1;
            }
            let mut look = end + 1;
            while look <= n_stations
                && look - end <= merge_gap
                && span[look] == SpanKind::Ground
                && !is_guarded(look)
                && (target != SpanKind::Bridge
                    || t_center[look] <= sea + p.bridge_water_clearance + 1.5)
            {
                look += 1;
            }
            if look <= n_stations && look - end <= merge_gap + 1 && span[look] == target {
                for slot in &mut span[(end + 1)..look] {
                    *slot = target;
                }
                continue;
            }
            i = end + 1;
        }
    }

    // Ensure Bridge spans are at least min_chord (64 m) long where room exists.
    let min_bridge_st = ((p.min_chord / ds).ceil() as usize).max(4);
    let mut i = 0usize;
    while i <= n_stations {
        if span[i] != SpanKind::Bridge {
            i += 1;
            continue;
        }
        let mut end = i;
        while end + 1 <= n_stations && span[end + 1] == SpanKind::Bridge {
            end += 1;
        }
        while end - i < min_bridge_st {
            let can_left = i > 0 && !is_guarded(i - 1) && span[i - 1] == SpanKind::Ground;
            let can_right = end + 1 <= n_stations && !is_guarded(end + 1) && span[end + 1] == SpanKind::Ground;
            if !can_left && !can_right {
                break;
            }
            if can_left {
                i -= 1;
                span[i] = SpanKind::Bridge;
            }
            if end - i < min_bridge_st && can_right {
                end += 1;
                span[end] = SpanKind::Bridge;
            }
        }
        i = end + 1;
    }

    // Prevent direct Bridge <-> Tunnel adjacency without a Ground transition bench.
    let min_bench = ((48.0 / ds).ceil() as usize).max(3);
    for idx in 0..n_stations {
        if (span[idx] == SpanKind::Bridge && span[idx + 1] == SpanKind::Tunnel)
            || (span[idx] == SpanKind::Tunnel && span[idx + 1] == SpanKind::Bridge)
        {
            if span[idx + 1] == SpanKind::Tunnel {
                for m in (idx + 1)..=(idx + min_bench).min(n_stations) {
                    if !wet[m] {
                        span[m] = SpanKind::Ground;
                    }
                }
            } else {
                for m in idx.saturating_sub(min_bench - 1)..=idx {
                    if !wet[m] {
                        span[m] = SpanKind::Ground;
                    }
                }
            }
        }
    }

    // 4. Solve one continuous longitudinal profile z(s) across all spans without dry-land viaducts.
    let mut lo = vec![0.0f32; n_stations + 1];
    let mut hi = vec![f32::INFINITY; n_stations + 1];
    let mut z = vec![0.0f32; n_stations + 1];

    for idx in 0..=n_stations {
        match span[idx] {
            SpanKind::Ground => {
                let floor = (t_center[idx] - p.max_ground_cut)
                    .max(lo_water[idx])
                    .max(sea + 2.5);
                let ceil = (t_center[idx] + p.max_ground_fill).max(floor);
                lo[idx] = floor;
                hi[idx] = ceil;
                z[idx] = t_center[idx].clamp(floor, ceil);
            }
            SpanKind::Bridge => {
                let deck_min = if wet[idx] {
                    sea + p.bridge_water_clearance
                } else {
                    t_center[idx].max(sea + 3.0)
                };
                let floor = lo_water[idx].max(deck_min);
                let ceil = (floor + 4.0).max(t_center[idx] + p.max_ground_fill);
                lo[idx] = floor;
                hi[idx] = ceil;
                z[idx] = floor;
            }
            SpanKind::Tunnel => {
                lo[idx] = sea + 2.5;
                z[idx] = t_center[idx].max(lo_water[idx]).max(sea + 3.0);
            }
        }
    }

    // Interpolate straight bore chords across Tunnel spans and seat tunnel portals on terrain.
    let mut idx = 0usize;
    while idx <= n_stations {
        if span[idx] != SpanKind::Tunnel {
            idx += 1;
            continue;
        }
        let mut end = idx;
        while end + 1 <= n_stations && span[end + 1] == SpanKind::Tunnel {
            end += 1;
        }
        let z_a = t_center[idx].max(lo_water[idx]).max(sea + 3.0);
        let z_b = t_center[end].max(lo_water[end]).max(sea + 3.0);
        for m in idx..=end {
            let frac = if end > idx {
                (m - idx) as f32 / (end - idx) as f32
            } else {
                0.0
            };
            let chord_z = z_a + frac * (z_b - z_a);
            if m == idx || m == end {
                lo[m] = chord_z;
                hi[m] = chord_z;
                z[m] = chord_z;
            } else if m > idx + 1 && m + 1 < end {
                let roof_cap = (t_max[m] - p.tunnel_portal_cover * 0.85).max(lo[m]);
                hi[m] = roof_cap;
                z[m] = chord_z.clamp(lo[m], roof_cap);
            } else {
                hi[m] = chord_z.max(lo[m]) + 1.5;
                z[m] = chord_z.max(lo[m]);
            }
        }
        idx = end + 1;
    }

    // Pin start and end stations (border portals & interior terminals) directly onto ground/deck datum.
    let z_first = t_center[0].max(lo_water[0]).max(sea + 2.5);
    let z_last = t_center[n_stations].max(lo_water[n_stations]).max(sea + 2.5);
    lo[0] = z_first;
    hi[0] = z_first;
    z[0] = z_first;
    lo[n_stations] = z_last;
    hi[n_stations] = z_last;
    z[n_stations] = z_last;

    // Smooth vertical curvature while enforcing [lo, hi] and span-appropriate grade limits.
    let mut scratch = z.clone();
    for _ in 0..24 {
        scratch[0] = z[0];
        scratch[n_stations] = z[n_stations];
        for m in 1..n_stations {
            scratch[m] = (0.25 * z[m - 1] + 0.5 * z[m] + 0.25 * z[m + 1]).clamp(lo[m], hi[m]);
        }
        z.copy_from_slice(&scratch);
        for m in 1..=n_stations {
            let g_lim = if span[m] == SpanKind::Ground && span[m - 1] == SpanKind::Ground {
                p.g_ground_max
            } else {
                p.g_struct.max(0.06)
            };
            z[m] = z[m]
                .clamp(z[m - 1] - g_lim * ds, z[m - 1] + g_lim * ds)
                .clamp(lo[m], hi[m].max(lo[m]));
        }
        for m in (0..n_stations).rev() {
            let g_lim = if span[m] == SpanKind::Ground && span[m + 1] == SpanKind::Ground {
                p.g_ground_max
            } else {
                p.g_struct.max(0.06)
            };
            z[m] = z[m]
                .clamp(z[m + 1] - g_lim * ds, z[m + 1] + g_lim * ds)
                .clamp(lo[m], hi[m].max(lo[m]));
        }
    }

    // 5. Partition contiguous spans and decimate into clean chords with bit-exact shared transition vertices.
    let stations_3d: Vec<[f32; 3]> = (0..=n_stations)
        .map(|m| clean_pt([xy[m][0], xy[m][1], z[m]]))
        .collect();

    let mut spans = Vec::new();
    let mut start = 0usize;
    while start < n_stations {
        let kind = span[start];
        let mut end = start + 1;
        while end < n_stations && span[end] == kind {
            end += 1;
        }
        let target_chord = if kind == SpanKind::Ground {
            p.target_ground_chord
        } else {
            p.target_struct_chord
        };
        let mut indices = decimate_span_indices(&xy, &z, start, end, ds, target_chord, p.min_chord);
        indices.dedup();
        let mut verts: Vec<[f32; 3]> = indices.into_iter().map(|m| stations_3d[m]).collect();
        verts.dedup();
        if verts.len() >= 2 {
            spans.push(CompiledSpan {
                kind,
                entry_id: span_entry_id(route_kind, kind),
                vertices: verts,
            });
        }
        start = end;
    }

    if spans.is_empty() {
        spans.push(CompiledSpan {
            kind: SpanKind::Ground,
            entry_id: span_entry_id(route_kind, SpanKind::Ground),
            vertices: vec![stations_3d[0], *stations_3d.last().unwrap()],
        });
    }
    Ok(spans)
}

/// Decimate a densely sampled 3D polyline while preserving endpoints, curvature, and minimum chord length.
fn decimate_polyline_3d(
    pts: &[[f32; 3]],
    target_chord: f32,
    min_chord: f32,
    max_xy_dev: f32,
    max_z_dev: f32,
) -> Vec<[f32; 3]> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut cum = Vec::with_capacity(pts.len());
    cum.push(0.0f32);
    for w in pts.windows(2) {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        cum.push(cum.last().copied().unwrap_or(0.0) + d);
    }
    let total_len = *cum.last().unwrap_or(&0.0);
    if total_len < min_chord * 2.0 {
        return vec![pts[0], *pts.last().unwrap()];
    }

    let mut out = vec![pts[0]];
    let mut cur = 0usize;
    let last = pts.len() - 1;
    while cur < last {
        if cum[last] - cum[cur] < min_chord * 1.5 {
            break;
        }
        let mut chosen = cur + 1;
        for cand in (cur + 1)..last {
            let span_s = cum[cand] - cum[cur];
            if span_s < min_chord {
                chosen = cand;
                continue;
            }
            if cum[last] - cum[cand] < min_chord {
                break;
            }
            if span_s > target_chord {
                break;
            }
            let (ax, ay, az) = (pts[cur][0], pts[cur][1], pts[cur][2]);
            let (bx, by, bz) = (pts[cand][0], pts[cand][1], pts[cand][2]);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = (dx * dx + dy * dy).max(1e-6);
            let mut ok = true;
            for mid in (cur + 1)..cand {
                let (mx, my, mz) = (pts[mid][0], pts[mid][1], pts[mid][2]);
                let t = (((mx - ax) * dx + (my - ay) * dy) / len2).clamp(0.0, 1.0);
                let xy_err = (mx - (ax + t * dx)).hypot(my - (ay + t * dy));
                let z_err = (mz - (az + t * (bz - az))).abs();
                if xy_err > max_xy_dev || z_err > max_z_dev {
                    ok = false;
                    break;
                }
            }
            if ok {
                chosen = cand;
            } else {
                break;
            }
        }
        let next_pt = pts[chosen];
        if out.last().is_none_or(|p| (p[0] - next_pt[0]).hypot(p[1] - next_pt[1]) >= 1.0) {
            out.push(next_pt);
        }
        cur = chosen;
    }
    let end_pt = pts[last];
    if out.len() >= 2 {
        let prev = *out.last().unwrap();
        if (prev[0] - end_pt[0]).hypot(prev[1] - end_pt[1]) < min_chord * 0.5 {
            out.pop();
        }
    }
    if out.last() != Some(&end_pt) {
        out.push(end_pt);
    }
    out
}

/// Keep `0x04F90CCD` shore docking lanes in wet water right along the coast so subterranean
/// shore `cParcel`s are never generated underneath buildable dry land.
fn project_shore_vertices_to_wet_coast(
    draft: &Draft,
    heights: &[u16],
    side: usize,
    verts: &[[f32; 3]],
) -> Vec<[f32; 3]> {
    if verts.len() < 2 || side < 16 || draft.side_meters < 1024.0 {
        return verts.to_vec();
    }
    let sea = draft.sea_level as f32;
    let cell = draft.side_meters as f32 / side as f32;
    let half = draft.side_meters as f32 / 2.0;
    let raw = super::map_editor_terrain::raw_per_meter(draft) as f32;
    // Require >= 1.5 m water depth (`sea - 1.5`) so shore segments sit cleanly in wet water.
    let wet_raw_limit = ((f64::from(sea) - 1.5 + 1024.0) * f64::from(raw)).round() as u16;
    let max_ring = ((768.0 / cell).ceil() as isize).clamp(4, side as isize / 2);

    let mut nudged = Vec::with_capacity(verts.len());
    for &v in verts {
        let tz = sample_height(draft, heights, side, v[0], v[1]);
        if tz <= sea - 0.5 {
            nudged.push(v);
            continue;
        }
        let gx0 = ((v[0] + half) / cell).round() as isize;
        let gy0 = ((v[1] + half) / cell).round() as isize;
        let mut best: Option<(f32, f32, f32)> = None;
        for r in 1..=max_ring {
            if let Some((bd, _, _)) = best {
                if (r as f32) * cell > bd + cell * 2.0 {
                    break;
                }
            }
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let (gx, gy) = (gx0 + dx, gy0 + dy);
                    if gx < 1 || gy < 1 || gx + 1 >= side as isize || gy + 1 >= side as isize {
                        continue;
                    }
                    let (ux, uy) = (gx as usize, gy as usize);
                    if heights[uy * side + ux] <= wet_raw_limit
                        && heights[uy * side + ux - 1] <= wet_raw_limit
                        && heights[uy * side + ux + 1] <= wet_raw_limit
                        && heights[(uy - 1) * side + ux] <= wet_raw_limit
                        && heights[(uy + 1) * side + ux] <= wet_raw_limit
                    {
                        let wx = (ux as f32 + 0.5) * cell - half;
                        let wy = (uy as f32 + 0.5) * cell - half;
                        let dist = (wx - v[0]).hypot(wy - v[1]);
                        if best.is_none_or(|(bd, _, _)| dist < bd) {
                            best = Some((dist, wx, wy));
                        }
                    }
                }
            }
        }
        if let Some((dist, wx, wy)) = best {
            let (ux_d, uy_d) = if dist > 1e-4 {
                ((wx - v[0]) / dist, (wy - v[1]) / dist)
            } else {
                (0.0, 0.0)
            };
            let tx = (wx + ux_d * 8.0).clamp(-half, half);
            let ty = (wy + uy_d * 8.0).clamp(-half, half);
            nudged.push(clean_pt([tx, ty, v[2]]));
        } else if sample_height(draft, heights, side, v[0], v[1]) <= sea + 1.0 {
            nudged.push(v);
        }
    }

    if nudged.len() < 2 {
        return Vec::new();
    }
    decimate_polyline_3d(&nudged, 128.0, 48.0, 8.0, 1.0)
}

// Resolve each raised chord from its two anchors, never from intermediate
// riverbed samples. Adjacent chords share a native path and a single deck.
fn manual_spans(
    draft: &Draft,
    heights: &[u16],
    side: usize,
    orig: &Route,
    samples: &[[f32; 3]],
) -> Result<Vec<CompiledSpan>, String> {
    let ground = |p: [f32; 3]| sample_height(draft, heights, side, p[0], p[1]);
    let anchor = |p: [f32; 3]| {
        if p[2] > 0.0 {
            ground(p).max(draft.sea_level as f32) + p[2]
        } else {
            ground(p)
        }
    };
    let mut spans: Vec<CompiledSpan> = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for pair in orig.vertices.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let end = start
            + 1
            + samples
                .get(start + 1..)
                .and_then(|tail| tail.iter().position(|p| *p == b))
                .ok_or("mapEditor.invalidRoute")?;
        let raised = a[2] > 0.0 || b[2] > 0.0;
        let kind = if raised {
            SpanKind::Bridge
        } else {
            SpanKind::Ground
        };
        let (za, zb) = (anchor(a), anchor(b));
        let mut line = Vec::new();
        for i in start..end {
            let (p, q) = (samples[i], samples[i + 1]);
            let steps = ((q[0] - p[0]).hypot(q[1] - p[1]) / 8.).ceil().max(1.) as usize;
            if steps > 65535 || count + steps > 65535 {
                return Err("map.routes.limitExceeded".into());
            }
            count += steps;
            for j in 0..steps {
                let u = j as f32 / steps as f32;
                let t = (i - start) as f32 / (end - start) as f32 + u / (end - start) as f32;
                let mut v = [p[0] + u * (q[0] - p[0]), p[1] + u * (q[1] - p[1]), 0.];
                v[2] = if raised {
                    za + t * (zb - za)
                } else {
                    ground(v)
                };
                line.push(clean_pt(v));
            }
        }
        line.push(clean_pt([b[0], b[1], zb]));
        start = end;
        let line = decimate_polyline_3d(&line, 96., 16., 1., 0.25);
        if let Some(last) = spans.last_mut().filter(|s| s.kind == kind) {
            last.vertices.extend_from_slice(&line[1..]);
        } else {
            spans.push(CompiledSpan {
                kind,
                entry_id: span_entry_id(&orig.kind, kind),
                vertices: line,
            });
        }
    }
    if orig.kind == "rail" {
        for span in &mut spans {
            if span.kind == SpanKind::Bridge {
                span.entry_id = sc_map::transport::RAIL_BRIDGE;
            }
        }
    }
    Ok(spans)
}

pub(crate) fn compile(draft: &Draft, heights: &[u16]) -> Result<Vec<CompiledRoute>, String> {
    let side = (heights.len() as f64).sqrt() as usize;
    if side == 0 || side * side != heights.len() {
        return Err("mapEditor.invalidDraft".into());
    }
    let mut out = Vec::with_capacity(draft.routes.len());
    let mut total = 0usize;

    for orig in &draft.routes {
        let mut route = orig.clone();
        if route.vertices.len() < 2 {
            total += route.vertices.len();
            if total > 65536 {
                return Err("map.routes.limitExceeded".into());
            }
            out.push(CompiledRoute {
                route,
                spans: Vec::new(),
            });
            continue;
        }

        if route.smooth.unwrap_or(route.snap_to_ground == Some(true)) {
            route.vertices = super::map_route_smoothing::sample(&route.vertices)?;
            if matches!(route.kind.as_str(), "shipping" | "shore") && route.vertices.len() > 2 {
                route.vertices = decimate_polyline_3d(&route.vertices, 128.0, 48.0, 6.0, 1.0);
            }
        }

        if route.snap_to_ground == Some(true)
            && ["road", "highway", "rail"].contains(&route.kind.as_str())
        {
            let total_len: f32 = route
                .vertices
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();

            if route.manual_elevation == Some(true) || (matches!(route.kind.as_str(), "highway" | "rail") && total_len >= 48.0) {
                let spans = if route.manual_elevation == Some(true) {
                    manual_spans(draft, heights, side, orig, &route.vertices)?
                } else { solve_highway_or_rail(
                    draft,
                    heights,
                    side,
                    &route.kind,
                    &route.vertices,
                    total,
                )? };
                let mut combined = Vec::new();
                for span in &spans {
                    for &v in &span.vertices {
                        if combined.last() != Some(&v) {
                            combined.push(v);
                        }
                    }
                }
                total += combined.len();
                if total > 65536 {
                    return Err("map.routes.limitExceeded".into());
                }
                route.vertices = combined;
                out.push(CompiledRoute { route, spans });
                continue;
            }

            let mut points = Vec::new();
            for pair in route.vertices.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                let steps = ((a[0] - b[0]).hypot(a[1] - b[1]) / 8.0).ceil().max(1.0) as usize;
                if steps > 65535 || total + points.len() + steps + 1 > 65536 {
                    return Err("map.routes.limitExceeded".into());
                }
                for i in 0..steps {
                    let t = i as f32 / steps as f32;
                    let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    points.push(clean_pt([x, y, sample_height(draft, heights, side, x, y)]));
                }
            }
            if let Some(p) = route.vertices.last() {
                points.push(clean_pt([
                    p[0],
                    p[1],
                    sample_height(draft, heights, side, p[0], p[1]),
                ]));
            }
            if total_len >= 96.0 && points.len() > 2 {
                points = decimate_polyline_3d(&points, 96.0, 32.0, 2.0, 0.25);
            }
            total += points.len();
            if total > 65536 {
                return Err("map.routes.limitExceeded".into());
            }
            let entry_id = base_entry_id(&route.kind).unwrap_or(0);
            let spans = if entry_id != 0 {
                vec![CompiledSpan {
                    kind: SpanKind::Ground,
                    entry_id,
                    vertices: points.clone(),
                }]
            } else {
                Vec::new()
            };
            route.vertices = points;
            out.push(CompiledRoute { route, spans });
            continue;
        }

        total += route.vertices.len();
        if total > 65536 {
            return Err("map.routes.limitExceeded".into());
        }
        let spans = if let Some(entry_id) = base_entry_id(&route.kind) {
            vec![CompiledSpan {
                kind: SpanKind::Ground,
                entry_id,
                vertices: route.vertices.clone(),
            }]
        } else {
            Vec::new()
        };
        out.push(CompiledRoute { route, spans });
    }
    Ok(out)
}

pub(super) fn resolve(draft: &Draft, heights: &[u16]) -> Result<Vec<Route>, String> {
    Ok(compile(draft, heights)?
        .into_iter()
        .map(|c| c.route)
        .collect())
}

/// Grade only `SpanKind::Ground` carriageways/trackbeds and taper longitudinal weight
/// at Bridge/Tunnel transitions so roadbeds never build dams across water or cut canyons
/// into tunnel roofs. Also sync ground vertex Z to the quantized heightfield.
pub(crate) fn roadbed_compiled(
    draft: &Draft,
    compiled: &mut [CompiledRoute],
    heights: &mut [u16],
) {
    let side = (heights.len() as f64).sqrt() as usize;
    if side == 0 || side * side != heights.len() {
        return;
    }
    let cell = draft.side_meters as f32 / side as f32;
    let half = draft.side_meters as f32 / 2.0;
    let raw = super::map_editor_terrain::raw_per_meter(draft) as f32;
    let sea_floor = draft.sea_level as f32 + 2.5;

    // Track (best_weight, distance, target_z) per grid cell.
    let mut best_grade = vec![(0.0f32, f32::INFINITY, 0.0f32); heights.len()];

    for item in compiled.iter() {
        if item.route.snap_to_ground != Some(true)
            || !matches!(item.route.kind.as_str(), "highway" | "rail")
        {
            continue;
        }
        let (w_flat, w_outer) = if item.route.kind == "rail" {
            (8.0f32, 28.0f32)
        } else {
            // 20 m flat carriageway + 34 m shoulder apron keeps embankment side slopes < 15% (< 21% parcel limit).
            (20.0f32, 54.0f32)
        };
        let sea_raw = ((draft.sea_level + 1024.0) * f64::from(raw)).round() as u16;
        let n_spans = item.spans.len();
        for (s_idx, span) in item.spans.iter().enumerate() {
            if span.kind != SpanKind::Ground || span.vertices.len() < 2 {
                continue;
            }
            let prev_kind = (s_idx > 0)
                .then(|| item.spans[s_idx - 1].kind)
                .filter(|&k| k != SpanKind::Ground);
            let next_kind = (s_idx + 1 < n_spans)
                .then(|| item.spans[s_idx + 1].kind)
                .filter(|&k| k != SpanKind::Ground);

            let fitted = super::map_exits::fitted_span(draft, item, s_idx);
            let line = fitted.as_deref().unwrap_or(&span.vertices);
            let n_segs = line.len() - 1;
            let mut seg_s0 = 0.0f32;
            let total_span_len: f32 = line
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();

            for (seg_idx, pair) in line.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = (dx * dx + dy * dy).max(1e-4);
                let seg_len = len2.sqrt();
                let grid = |v: f32| ((v + half) / cell).clamp(0.0, (side - 1) as f32) as usize;
                let pad = w_outer + 2.0;

                for y in grid(a[1].min(b[1]) - pad)..=grid(a[1].max(b[1]) + pad) {
                    for x in grid(a[0].min(b[0]) - pad)..=grid(a[0].max(b[0]) + pad) {
                        let cell_idx = y * side + x;
                        let (px, py) = (x as f32 * cell - half - a[0], y as f32 * cell - half - a[1]);
                        let raw_proj = (px * dx + py * dy) / seg_len;

                        // Prevent circular end-cap from spilling into water or tunnel overburden!
                        if seg_idx == 0 {
                            match prev_kind {
                                Some(SpanKind::Tunnel) if raw_proj < 0.0 => continue,
                                Some(SpanKind::Bridge)
                                    if raw_proj < -4.0 || heights[cell_idx] <= sea_raw =>
                                {
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        if seg_idx + 1 == n_segs {
                            match next_kind {
                                Some(SpanKind::Tunnel) if raw_proj > seg_len => continue,
                                Some(SpanKind::Bridge)
                                    if raw_proj > seg_len + 4.0 || heights[cell_idx] <= sea_raw =>
                                {
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        let t = (raw_proj / seg_len).clamp(0.0, 1.0);
                        let d = (px - t * dx).hypot(py - t * dy);
                        if d >= w_outer {
                            continue;
                        }
                        let w_lat = 1.0 - smootherstep((d - w_flat) / (w_outer - w_flat));
                        let mut w_long = 1.0f32;
                        let s_along = seg_s0 + raw_proj;
                        match prev_kind {
                            // Bridge abutments hold full weight right up to s_along == 0 so deck Z has 0.0 m step!
                            Some(SpanKind::Bridge) if s_along < 0.0 => {
                                w_long = w_long.min(smootherstep((s_along + 4.0) / 4.0));
                            }
                            // Tunnel portals taper longitudinally so overburden above the portal face is not trenched.
                            Some(SpanKind::Tunnel) => {
                                w_long = w_long.min(smootherstep((s_along + 2.0) / 24.0));
                            }
                            _ => {}
                        }
                        let rem = total_span_len - s_along;
                        match next_kind {
                            Some(SpanKind::Bridge) if rem < 0.0 => {
                                w_long = w_long.min(smootherstep((rem + 4.0) / 4.0));
                            }
                            Some(SpanKind::Tunnel) => {
                                w_long = w_long.min(smootherstep((rem + 2.0) / 24.0));
                            }
                            _ => {}
                        }
                        let weight = w_lat * w_long;
                        if weight <= 1e-4 {
                            continue;
                        }
                        let target_z = (a[2] + t * (b[2] - a[2])).max(sea_floor);
                        let slot = &mut best_grade[cell_idx];
                        if weight > slot.0 + 1e-4 || ((weight - slot.0).abs() <= 1e-4 && d < slot.1) {
                            *slot = (weight, d, target_z);
                        }
                    }
                }
                seg_s0 += seg_len;
            }
        }
    }

    for (h, (weight, distance, z)) in heights.iter_mut().zip(best_grade) {
        if !distance.is_finite() || weight <= 0.0 {
            continue;
        }
        let target_raw = (z + 1024.0) * raw;
        *h = (*h as f32 + weight * (target_raw - *h as f32))
            .round()
            .clamp(0.0, 65535.0) as u16;
    }

    // Re-sample Ground vertices (except shared Bridge/Tunnel transition joints) onto post-roadbed heights
    // so bConformToTerrain paths and Road/Rail Portals agree with final u16 terrain within < 0.03 m.
    for item in compiled.iter_mut() {
        if item.route.snap_to_ground != Some(true)
            || !matches!(item.route.kind.as_str(), "highway" | "rail")
        {
            continue;
        }
        let n_spans = item.spans.len();
        for s_idx in 0..n_spans {
            if item.spans[s_idx].kind != SpanKind::Ground {
                continue;
            }
            let lock_first = s_idx > 0 && item.spans[s_idx - 1].kind != SpanKind::Ground;
            let lock_last = s_idx + 1 < n_spans && item.spans[s_idx + 1].kind != SpanKind::Ground;
            let v_len = item.spans[s_idx].vertices.len();
            for (v_idx, v) in item.spans[s_idx].vertices.iter_mut().enumerate() {
                if (v_idx == 0 && lock_first) || (v_idx + 1 == v_len && lock_last) {
                    continue;
                }
                v[2] = clean_f32(sample_height(draft, heights, side, v[0], v[1]));
            }
        }
        let mut combined = Vec::new();
        for span in &item.spans {
            for &v in &span.vertices {
                if combined.last() != Some(&v) {
                    combined.push(v);
                }
            }
        }
        item.route.vertices = combined;
    }

    // Project any inland `shore` (`0x04F90CCD`) docking segments out to actual wet water so
    // subterranean shore `cParcel`s never collide with streets placed on coastal land.
    for item in compiled.iter_mut() {
        if item.route.kind != "shore" || item.spans.is_empty() {
            continue;
        }
        let projected = project_shore_vertices_to_wet_coast(draft, heights, side, &item.route.vertices);
        if projected.len() >= 2 {
            item.route.vertices = projected.clone();
            item.spans = vec![CompiledSpan {
                kind: SpanKind::Ground,
                entry_id: SHIPPING_SHORE,
                vertices: projected,
            }];
        } else {
            item.route.vertices.clear();
            item.spans.clear();
        }
    }
}

/// Convert compiled routes into native `EcoPathSet` v6 routes (`Ground`, `Bridge`, `Tunnel`),
/// preventing unintended 3D vertex collisions across unrelated non-shore routes.
pub(crate) fn transport_routes(
    draft: &Draft,
    compiled: &[CompiledRoute],
    heights: &[u16],
) -> Result<Vec<sc_map::transport::Route>, String> {
    let out = transport_spans(draft, compiled, heights)?;
    if !out
        .iter()
        .any(|route| sc_map::transport::is_highway_entry(route.entry_id))
    {
        return Err("mapEditor.highwayRequired".into());
    }
    Ok(out)
}

/// A preview can contain water or rail before the required highway is drawn.
pub(crate) fn transport_spans(
    draft: &Draft,
    compiled: &[CompiledRoute],
    heights: &[u16],
) -> Result<Vec<sc_map::transport::Route>, String> {
    let mut out = Vec::new();
    let mut occupied = std::collections::HashSet::<[u32; 3]>::new();

    for (orig, item) in draft.routes.iter().zip(compiled) {
        if orig.vertices.len() < 2 {
            continue;
        }
        if base_entry_id(&orig.kind).is_none() {
            return Err("mapEditor.routeKindUnverified".into());
        }
        let is_water_lane = matches!(orig.kind.as_str(), "shipping" | "shore");
        for (s_idx, span) in item.spans.iter().enumerate() {
            if span.vertices.len() < 2 {
                continue;
            }
            let mut verts = span.vertices.clone();
            let v_len = verts.len();
            for (v_idx, v) in verts.iter_mut().enumerate() {
                let is_shared_prev = s_idx > 0 && v_idx == 0;
                let is_water_endpoint = is_water_lane && (v_idx == 0 || v_idx + 1 == v_len);
                if is_shared_prev || is_water_endpoint {
                    continue;
                }
                let mut key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
                while occupied.contains(&key) {
                    v[2] = f32::from_bits(v[2].to_bits().wrapping_add(1));
                    key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
                }
                occupied.insert(key);
            }
            out.push(sc_map::transport::Route {
                entry_id: span.entry_id,
                vertices: verts,
            });
        }
    }
    let side=(heights.len() as f64).sqrt() as usize;
    let mut directed=Vec::new();
    for lane in &out {
        if lane.entry_id==SHIPPING_SHORE {
            let runs = sc_map::coastal_direction::water_right(&lane.vertices, draft.sea_level,
                |x,y| f64::from(sample_height(draft,heights,side,x,y)));
            match runs {
                Ok(runs) => for vertices in runs {
                    directed.push(sc_map::transport::Route {entry_id:SHIPPING_SHORE,vertices});
                },
                // The material includes a transverse link from the shipping lane
                // to the shore lane. On a straight coast both sides are equally
                // wet. Only an actual two-ended junction defines its direction.
                Err(e) if e == "mapEditor.shoreWaterSideAmbiguous" => {
                    let touches = |p: &[f32; 3], entry| out.iter().any(|other|
                        !std::ptr::eq(other, lane) && other.entry_id == entry &&
                        other.vertices.iter().any(|q| p[..2] == q[..2]));
                    let a = lane.vertices.first().unwrap();
                    let b = lane.vertices.last().unwrap();
                    let mut link = lane.clone();
                    if touches(a, SHIPPING_MAIN) && touches(b, SHIPPING_SHORE) {
                        directed.push(link);
                    } else if touches(b, SHIPPING_MAIN) && touches(a, SHIPPING_SHORE) {
                        link.vertices.reverse();
                        directed.push(link);
                    } else if sc_map::half_coast::routes().iter().any(|stock|
                        stock.entry_id == SHIPPING_SHORE &&
                        stock.vertices.first().is_some_and(|v| v[..2] == a[..2]) &&
                        stock.vertices.last().is_some_and(|v| v[..2] == b[..2]) &&
                        draft.routes.iter().any(|r| r.kind == "shore" && r.vertices == stock.vertices)
                    ) {
                        // A submerged preset retains its supplied direction.
                        directed.push(link);
                    } else { return Err(e); }
                }
                Err(e) => return Err(e),
            }
        }else{directed.push(lane.clone());}
    }
    Ok(directed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_crossing_roundtrip_and_transport() {
        let mut d = super::super::map_editor::defaults(523);
        d.routes.truncate(2);
        for r in &mut d.routes {
            r.manual_elevation = Some(true);
            r.snap_to_ground = Some(true);
        }
        d.routes[0].kind = "highway".into();
        d.routes[0].vertices = vec![[-500., 0., 0.], [500., 0., 0.]];
        d.routes[1].kind = "rail".into();
        d.routes[1].vertices = vec![
            [0., -500., 0.],
            [0., -250., 0.],
            [0., -50., 12.],
            [0., 50., 12.],
            [0., 250., 0.],
            [0., 500., 0.],
        ];
        let d: Draft = serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
        let mut h = vec![50000; 512 * 512];
        let mut c = compile(&d, &h).unwrap();
        roadbed_compiled(&d, &mut c, &mut h);
        let paths = transport_routes(&d, &c, &h).unwrap();
        sc_map::transport::encode_paths_smooth(&paths).unwrap();
        assert_eq!(
            paths.iter().map(|p| p.entry_id).collect::<Vec<_>>(),
            vec![
                HIGHWAY_GROUND,
                RAIL_GROUND,
                sc_map::transport::RAIL_BRIDGE,
                RAIL_GROUND
            ]
        );
        assert_eq!(paths[1].vertices.last(), paths[2].vertices.first());
        assert_eq!(paths[2].vertices.last(), paths[3].vertices.first());
        assert!(paths[2]
            .vertices
            .iter()
            .any(|p| p[2] >= paths[0].vertices[0][2] + 11.9));
    }

    #[test]
    fn manual_water_crossing_requires_explicit_lift() {
        let mut d = super::super::map_editor::defaults(523);
        d.routes.truncate(1);
        d.routes[0].manual_elevation = Some(true);
        d.routes[0].snap_to_ground = Some(true);
        d.routes[0].vertices = vec![
            [-500., 0., 0.],
            [-200., 0., 0.],
            [200., 0., 0.],
            [500., 0., 0.],
        ];
        let h = vec![0; 512 * 512];
        let ground = compile(&d, &h).unwrap();
        assert!(ground[0].spans.iter().all(|s| s.entry_id == HIGHWAY_GROUND));
        d.routes[0].vertices[1][2] = 12.;
        d.routes[0].vertices[2][2] = 12.;
        let raised = compile(&d, &h).unwrap();
        assert_eq!(raised[0].spans[0].entry_id, HIGHWAY_BRIDGE);
        assert!(raised[0]
            .route
            .vertices
            .iter()
            .filter(|v| v[0].abs() <= 200.)
            .all(|v| (v[2] - d.sea_level as f32 - 12.).abs() < 0.01));
    }

    #[test]
    fn smooth_control_points_roundtrip_and_share_preview_build_samples() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.routes.truncate(1);
        draft.routes[0].smooth = Some(true);
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![
            [-4096., 0., 99.],
            [-1000., 500., 99.],
            [0., 1000., 99.],
            [4096., 200., 99.],
        ];
        let root =
            crate::test_scratch::scratch_base().join(format!("smooth-routes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let loaded: Draft = serde_json::from_slice(&serde_json::to_vec(&draft).unwrap()).unwrap();
        let heights = super::super::map_editor_terrain::height_field(&root, &loaded).unwrap();
        let resolved = resolve(&loaded, &heights).unwrap();
        assert!(resolved[0].vertices.len() > draft.routes[0].vertices.len());
        assert!(resolved[0].vertices.iter().all(|p| p[0] >= -4096. && p[0] <= 4096.));
        let preview =
            super::super::map_editor::preview(&root, &serde_json::json!({"draft": loaded})).unwrap();
        assert_eq!(
            preview["resolvedRoutes"],
            serde_json::to_value(&resolved).unwrap()
        );
        let mut compiled_list = compile(&loaded, &heights).unwrap();
        let mut build_heights = heights.clone();
        roadbed_compiled(&loaded, &mut compiled_list, &mut build_heights);
        let encoded = transport_routes(&loaded, &compiled_list, &build_heights).unwrap();
        sc_map::transport::encode_paths(&encoded).unwrap();
        let mut manual_hw = loaded.clone();
        manual_hw.routes = resolved;
        manual_hw.routes[0].snap_to_ground = Some(false);
        let highway = super::super::map_editor_terrain::highway(&manual_hw).unwrap();
        assert_eq!(highway.controls[3], *manual_hw.routes[0].vertices.last().unwrap());
        for kind in ["road", "rail", "shipping", "shore"] {
            let mut manual = loaded.clone();
            manual.routes[0].kind = kind.into();
            manual.routes[0].snap_to_ground = Some(false);
            let points = resolve(&manual, &heights).unwrap()[0].vertices.clone();
            assert!(points.len() > 4);
            assert!(points.iter().all(|p| (p[2] - 99.).abs() < 0.001));
        }
        draft.routes[0].vertices.truncate(1);
        assert!(super::super::map_editor::preview(&root, &serde_json::json!({"draft": draft})).is_ok());
        assert_eq!(
            super::super::map_editor::ensure_buildable(&draft).unwrap_err(),
            "mapEditor.highwayRequired"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_setting_and_preview_share_the_packaged_heights() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.routes.retain(|r| r.kind != "shore");
        draft.generation.mode = "noise".into();
        draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![[-100., 0., 99.], [100., 0., 99.]];
        let root =
            crate::test_scratch::scratch_base().join(format!("ground-routes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let bytes = serde_json::to_vec(&draft).unwrap();
        let loaded: Draft = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(loaded.routes[0].snap_to_ground, Some(true));
        // Production resolves open highway endpoints on a copy before sampling
        // terrain. The preview must preserve the authored controls separately.
        let mut build = loaded.clone();
        super::super::map_boundary::snap_route_ends(&mut build).unwrap();
        assert_eq!(build.routes[0].vertices, [[-4096., 0., 99.], [4096., 0., 99.]]);
        let terrain = super::super::map_editor_terrain::terrain(&root, &build).unwrap();
        super::super::map_boundary::connect_shipping(&mut build, &terrain.heights);
        let resolved = resolve(&build, &terrain.heights).unwrap();
        let preview =
            super::super::map_editor::preview(&root, &serde_json::json!({"draft": loaded})).unwrap();
        assert_eq!(
            preview["resolvedRouteSpans"][0]["controls"],
            serde_json::json!([[-100., 0., 99.], [100., 0., 99.]])
        );
        assert_eq!(
            preview["resolvedRoutes"],
            serde_json::to_value(&resolved).unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ground_lanes_follow_interior_relief_and_manual_water_lanes_keep_z() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.side_meters = 32.;
        draft.routes.truncate(1);
        let lane = &mut draft.routes[0];
        lane.vertices = vec![[-16., 0., 99.], [8., 0., 99.]];
        let heights = vec![32768, 33088, 33408, 32768].repeat(4);
        for kind in ["highway", "road", "rail"] {
            draft.routes[0].kind = kind.into();
            draft.routes[0].snap_to_ground = Some(true);
            let resolved = resolve(&draft, &heights).unwrap();
            assert_eq!(resolved[0].vertices.len(), 4);
            assert_eq!(resolved[0].vertices[1][2], 10.);
            assert_eq!(resolved[0].vertices[2][2], 20.);
            let raised: Vec<u16> = heights.iter().map(|v| v + 32).collect();
            assert_eq!(resolve(&draft, &raised).unwrap()[0].vertices[2][2], 21.);
            assert_eq!(draft.routes[0].vertices[0][2], 99.);
        }
        for setting in [None, Some(false)] {
            draft.routes[0].snap_to_ground = setting;
            assert_eq!(resolve(&draft, &heights).unwrap()[0].vertices, draft.routes[0].vertices);
        }
        draft.routes[0].kind = "shipping".into();
        draft.routes[0].snap_to_ground = Some(true);
        assert_eq!(resolve(&draft, &heights).unwrap()[0].vertices, draft.routes[0].vertices);
    }

    #[test]
    fn highway_and_rail_auto_bridge_over_water_and_auto_tunnel_through_mountains() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.side_meters = 8192.;
        draft.sea_level = -870.;
        draft.routes.truncate(2);
        // Highway & rail running West (-4096) -> Bay (-1800..-800) -> Mountain (+800..+1800) -> East (+4096).
        draft.routes[0].kind = "highway".into();
        draft.routes[0].smooth = Some(true);
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![[-4096., 0., 0.], [4096., 0., 0.]];

        draft.routes[1].kind = "rail".into();
        draft.routes[1].smooth = Some(true);
        draft.routes[1].snap_to_ground = Some(true);
        draft.routes[1].vertices = vec![[-4096., 256., 0.], [4096., 256., 0.]];

        let side = 1024usize;
        let cell = 8.0f64;
        let half = 4096.0f64;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let wx = x as f64 * cell - half;
                let z = if (-1800.0..-800.0).contains(&wx) {
                    -910.0 // 40 m deep bay!
                } else if (800.0..1800.0).contains(&wx) {
                    let u = 1.0 - ((wx - 1300.0).abs() / 500.0);
                    -860.0 + 95.0 * u // 95 m steep mountain ridge!
                } else {
                    -860.0 // +10 m dry plain
                };
                heights[y * side + x] = ((z + 1024.0) * 32.0).round() as u16;
            }
        }
        let orig_bay_cell = heights[512 * side + ((4096.0 - 1300.0) / 8.0) as usize];
        let orig_peak_cell = heights[512 * side + ((4096.0 + 1300.0) / 8.0) as usize];

        let mut compiled = compile(&draft, &heights).unwrap();
        // Both highway and rail must contain Ground + Bridge + Tunnel spans!
        assert!(compiled[0].spans.iter().any(|s| s.entry_id == HIGHWAY_GROUND));
        assert!(compiled[0].spans.iter().any(|s| s.entry_id == HIGHWAY_BRIDGE));
        assert!(compiled[0].spans.iter().any(|s| s.entry_id == HIGHWAY_TUNNEL));
        assert!(compiled[1].spans.iter().any(|s| s.entry_id == RAIL_GROUND));
        assert!(compiled[1].spans.iter().any(|s| s.entry_id == RAIL_TRESTLE));
        assert!(compiled[1].spans.iter().any(|s| s.entry_id == RAIL_TUNNEL));

        // All chords >= 64 m (no 24 m micro-segments!), and no vertex underwater!
        for item in &compiled {
            for span in &item.spans {
                for w in span.vertices.windows(2) {
                    let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    assert!(len >= 63.5, "micro-chord {len} m on {:?}", span.kind);
                }
                for v in &span.vertices {
                    assert!(v[2] >= -867.5, "submerged vertex {:?} on {:?}", v, span.kind);
                }
            }
        }

        roadbed_compiled(&draft, &mut compiled, &mut heights);
        // Roadbed MUST NOT raise an earthen dam in the bay or carve a canyon through the mountain peak!
        assert_eq!(
            heights[512 * side + ((4096.0 - 1300.0) / 8.0) as usize],
            orig_bay_cell
        );
        assert_eq!(
            heights[512 * side + ((4096.0 + 1300.0) / 8.0) as usize],
            orig_peak_cell
        );

        // Native EcoPathSet v6 encoding succeeds with exact closed junction rings!
        let native_routes = transport_routes(&draft, &compiled, &heights).unwrap();
        let bytes = sc_map::transport::encode_paths(&native_routes).unwrap();
        assert_eq!(&bytes[..4], &6u32.to_be_bytes());
    }

    #[test]
    fn san_diego_v6_csv_portal_tangent_bay_bridge_and_chord_spacing() {
        let csv = include_str!("../../../docs/re/san-diego-v6-highway-points.csv");
        let pts: Vec<[f32; 3]> = csv
            .lines()
            .skip(1)
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let mut it = l.trim().split(',').map(|s| s.parse::<f32>().unwrap());
                [it.next().unwrap(), it.next().unwrap(), it.next().unwrap()]
            })
            .collect();
        assert_eq!(pts.len(), 290);

        let mut draft = super::super::map_editor::defaults(523);
        draft.generation.mode = "grayscale".into();
        draft.side_meters = 8192.;
        draft.sea_level = -965.;
        draft.routes.truncate(1);
        draft.routes[0].kind = "highway".into();
        draft.routes[0].smooth = Some(false);
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = pts;

        let side = 1024usize;
        let cell = 8.0f64;
        let half = 4096.0f64;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let wx = x as f64 * cell - half;
                let wy = y as f64 * cell - half;
                let d_bay = (wx + 320.0).hypot(wy - 3200.0);
                let z = if d_bay < 420.0 {
                    -991.77 // San Diego Bay (-26.77 m underwater)
                } else if wx < 50.0 {
                    -964.20 // Low coastal plain (+0.80 m above sea, vulnerable to street trenching)
                } else {
                    // Gently rising mesa toward east/north-east
                    (-932.0 + ((wx - 400.0).max(0.0) / 900.0) * 30.0).clamp(-960.0, -900.0)
                };
                heights[y * side + x] = ((z + 1024.0) * 32.0).round() as u16;
            }
        }

        // Issue 2: Coastal freeboard raises low inland plains (> 56 m from bay) to >= sea + 4.45 m.
        super::super::map_editor_terrain::apply_coastal_freeboard(&draft, &mut heights).unwrap();
        let plain_idx = ((1500.0 + half) / cell) as usize * side + ((-1500.0 + half) / cell) as usize;
        let plain_z = f64::from(heights[plain_idx]) / 32.0 - 1024.0;
        assert!(plain_z >= draft.sea_level + 4.45, "coastal plain z={plain_z}");

        let bay_idx = ((3200.0 + half) / cell) as usize * side + ((-320.0 + half) / cell) as usize;
        let bay_before = heights[bay_idx];

        // Issue 1b & Issue 4: Compile + masked roadbed + native routes.
        let mut compiled = compile(&draft, &heights).unwrap();
        roadbed_compiled(&draft, &mut compiled, &mut heights);
        assert_eq!(heights[bay_idx], bay_before, "roadbed must not dam San Diego Bay");

        assert!(compiled[0].spans.iter().any(|s| s.entry_id == HIGHWAY_BRIDGE));
        assert_eq!(compiled[0].spans.first().unwrap().entry_id, HIGHWAY_GROUND);
        assert_eq!(compiled[0].spans.last().unwrap().entry_id, HIGHWAY_GROUND);

        for span in &compiled[0].spans {
            for w in span.vertices.windows(2) {
                let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                assert!(len >= 63.5, "San Diego V6 micro-chord {len} m on {:?}", span.kind);
            }
            for v in &span.vertices {
                assert!(v[2] >= draft.sea_level as f32 + 2.5, "submerged vertex {:?}", v);
            }
        }

        let native_routes = transport_routes(&draft, &compiled, &heights).unwrap();
        let encoded = sc_map::transport::encode_paths(&native_routes).unwrap();
        assert_eq!(&encoded[..4], &6u32.to_be_bytes());

        // Issue 1a, 1c, 1d: Connected city portal Z, outward North rotation, and trading connection XY.
        draft.routes = compiled.into_iter().map(|c| c.route).collect();
        let city = super::super::map_editor_terrain::connected_city(&draft).unwrap();
        let portal = city
            .starters
            .iter()
            .find(|s| s.1 == 0xa70f_d2ca)
            .expect("Road Portal")
            .2;
        let terrain_at_portal = sample_height(&draft, &heights, side, portal[0], portal[1]);
        assert!(
            (portal[2] - terrain_at_portal).abs() <= 0.15,
            "portal z={} vs terrain={terrain_at_portal}",
            portal[2]
        );

        let segs: Vec<([f32; 3], [f32; 3], u32)> = native_routes
            .iter()
            .flat_map(|r| r.vertices.windows(2).map(move |w| (w[0], w[1], r.entry_id)))
            .collect();
        let rot = sc_properties::region_state::authoring::portal_rotation_for_segments(
            0xa70f_d2ca,
            portal,
            &segs,
        )
        .expect("portal rotation");
        // Local +Y (rot[3..6]) must point outward toward North border (+Y), NOT Cape Trinity's South (-1)!
        assert!(rot[4] > 0.90, "expected Northward outward tangent, got rot={rot:?}");
        let det = rot[0] * rot[4] - rot[1] * rot[3];
        assert!((det - 1.0).abs() < 1e-5, "det={det}");

        let trading = city
            .starters
            .iter()
            .find(|s| s.1 == 0x4109_a3cd)
            .expect("Trading_City_Connection")
            .2;
        assert!(
            (trading[0] - 2048.0).hypot(trading[1]) > 500.0,
            "Trading_City_Connection should follow highway midpoint, got {trading:?}"
        );
    }

    #[test]
    fn dry_plateau_rail_descent_and_bridge_abutments_never_float_or_step() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.generation.mode = "grayscale".into();
        draft.generation.native_heights = true;
        draft.generation.max_elevation = Some(-600.0);
        draft.side_meters = 8192.0;
        draft.sea_level = -1000.0;
        draft.routes.truncate(3);

        // 1) All-dry San Diego plateau-to-plain railway: North border (1674.07, 4096, -842.37)
        //    descending ~5.6% across dry hillsides to interior terminal (1279.64, 1635.45, -983.36).
        draft.routes[0].kind = "rail".into();
        draft.routes[0].smooth = Some(true);
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![
            [1674.07, 4096.0, 0.0],
            [1718.0, 3570.0, 0.0],
            [1560.0, 2750.0, 0.0],
            [1279.64, 1635.45, 0.0],
        ];

        // 2) Dry coastal-bench highway (-991.36 m > sea -1000.0 m): must stay 100% HIGHWAY_GROUND.
        draft.routes[1].kind = "highway".into();
        draft.routes[1].smooth = Some(true);
        draft.routes[1].snap_to_ground = Some(true);
        draft.routes[1].vertices = vec![
            [443.79, 4096.0, 0.0],
            [-236.54, 3333.02, 0.0],
            [-361.84, 3128.61, 0.0],
            [1263.01, 4096.0, 0.0],
        ];

        // 3) Water-crossing rail over an actual -1018 m channel at y = -1200..-800:
        //    must emit RAIL_TRESTLE (0x5509DDA9) with smooth 0.0 m step abutments on both banks.
        draft.routes[2].kind = "rail".into();
        draft.routes[2].smooth = Some(false);
        draft.routes[2].snap_to_ground = Some(true);
        draft.routes[2].vertices = vec![[-2200.0, -2400.0, 0.0], [-2200.0, 0.0, 0.0]];

        let rpm = super::super::map_editor_terrain::raw_per_meter(&draft);
        let side = 1024usize;
        let cell = 8.0f64;
        let half = 4096.0f64;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let wx = x as f64 * cell - half;
                let wy = y as f64 * cell - half;
                let z = if wx < -1800.0 && (-1200.0..-800.0).contains(&wy) {
                    -1018.0 // 18 m deep water channel for route[2]
                } else if wx > 900.0 && wy > 1400.0 {
                    // Plateau descending smoothly from -842.37 m at y=4096 to -983.36 m at y=1635.45
                    let t = ((wy - 1635.45) / (4096.0 - 1635.45)).clamp(0.0, 1.0);
                    -983.36 + t * (-842.37 - (-983.36))
                } else {
                    // Dry coastal plain at -991.36 m (+8.64 m above -1000 m sea)
                    -991.36 + ((wy - 3100.0).max(0.0) / 1000.0) * 60.0
                };
                heights[y * side + x] = ((z + 1024.0) * rpm).round().clamp(0.0, 65535.0) as u16;
            }
        }

        let mut compiled = compile(&draft, &heights).unwrap();
        // Route 0 (all-dry plateau railway): ZERO bridges, single continuous RAIL_GROUND span!
        assert_eq!(compiled[0].spans.len(), 1, "dry railway spans: {:?}", compiled[0].spans);
        assert_eq!(compiled[0].spans[0].entry_id, RAIL_GROUND);

        // Route 1 (all-dry highway above -1000 m sea): ZERO false bridges, single HIGHWAY_GROUND span!
        assert_eq!(compiled[1].spans.len(), 1, "dry highway spans: {:?}", compiled[1].spans);
        assert_eq!(compiled[1].spans[0].entry_id, HIGHWAY_GROUND);

        // Route 2 (water-crossing rail): uses piered RAIL_TRESTLE (0x5509DDA9), never pierless 0x6F140E38!
        assert!(compiled[2].spans.iter().any(|s| s.entry_id == RAIL_TRESTLE));
        assert!(!compiled[2].spans.iter().any(|s| s.entry_id == 0x6f14_0e38));

        roadbed_compiled(&draft, &mut compiled, &mut heights);

        // Every vertex of the dry railway (including interior terminal!) sits flush on final terrain.
        for v in &compiled[0].spans[0].vertices {
            let tz = sample_height(&draft, &heights, side, v[0], v[1]);
            assert!(
                (v[2] - tz).abs() <= 0.12,
                "dry rail vertex {v:?} floated off terrain {tz}"
            );
        }
        let end_v = *compiled[0].spans[0].vertices.last().unwrap();
        let end_tz = sample_height(&draft, &heights, side, end_v[0], end_v[1]);
        assert!((end_v[2] - end_tz).abs() <= 0.05, "rail terminal z={} vs {end_tz}", end_v[2]);

        // Bridge abutment check on Route 2: Ground <-> Bridge joints have graded abutments (no 5 m cliff!).
        for pair in compiled[2].spans.windows(2) {
            let joint = *pair[0].vertices.last().unwrap();
            assert_eq!(joint, pair[1].vertices[0], "shared joint vertex mismatch");
            let abutment_tz = sample_height(&draft, &heights, side, joint[0], joint[1]);
            assert!(
                (joint[2] - abutment_tz).abs() <= 0.45,
                "bridge abutment cliff remained at {joint:?}: terrain={abutment_tz}"
            );
        }
    }

    #[test]
    fn water_and_shore_lanes_decimate_micro_segments_and_project_off_dry_land() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.generation.mode = "grayscale".into();
        draft.generation.native_heights = true;
        draft.side_meters = 8192.0;
        draft.sea_level = -200.0;
        draft.routes.truncate(3);

        draft.routes[0].kind = "highway".into();
        draft.routes[0].smooth = Some(true);
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![[4096.0, 2425.0, -155.0], [2146.0, 4096.0, -163.0]];

        draft.routes[1].kind = "shipping".into();
        draft.routes[1].smooth = Some(true);
        draft.routes[1].snap_to_ground = Some(false);
        draft.routes[1].vertices = vec![
            [-1762.5, 4096.0, -193.0],
            [-800.0, 1200.0, -193.0],
            [200.0, -400.0, -193.0],
            [1086.8, -1912.8, -193.0],
        ];

        // Shore route drawn ~120 m inland on dry Downtown land (x = 620, where bay water starts at x >= 740).
        draft.routes[2].kind = "shore".into();
        draft.routes[2].smooth = Some(true);
        draft.routes[2].snap_to_ground = Some(false);
        draft.routes[2].vertices = vec![
            [620.0, 1400.0, -193.0],
            [640.0, 200.0, -193.0],
            [610.0, -1100.0, -193.0],
        ];

        let rpm = super::super::map_editor_terrain::raw_per_meter(&draft);
        let side = 1024usize;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let wx = x as f64 * 8.0 - 4096.0;
                // West of x = 740 (except west bay wx < -400) is dry land at -185 m (+15 m above sea -200 m);
                // East bay wx >= 740 and West bay wx < -400 are -220 m deep water.
                let z = if wx >= 740.0 || wx < -400.0 { -220.0 } else { -185.0 };
                heights[y * side + x] = ((z + 1024.0) * rpm).round() as u16;
            }
        }

        let mut compiled = compile(&draft, &heights).unwrap();
        // Smoothed shipping (~7.1 km) must decimate cleanly instead of exploding into 880+ 8 m segments.
        assert!(compiled[1].route.vertices.len() <= 80, "shipping vertices={}", compiled[1].route.vertices.len());
        for w in compiled[1].route.vertices.windows(2) {
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            assert!(d >= 40.0, "water micro-segment {d} m");
        }

        roadbed_compiled(&draft, &mut compiled, &mut heights);
        assert!(compiled[2].spans.len() == 1 && compiled[2].route.vertices.len() >= 2);
        for v in &compiled[2].route.vertices {
            let tz = sample_height(&draft, &heights, side, v[0], v[1]);
            assert!(tz <= -200.5, "shore vertex {v:?} remained on dry land (terrain_z={tz})");
        }
        for w in compiled[2].route.vertices.windows(2) {
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            assert!(d >= 24.0, "shore micro-segment {d} m");
        }

        let native = transport_routes(&draft, &compiled, &heights).unwrap();
        let encoded = sc_map::transport::encode_paths_smooth(&native).unwrap();
        assert_eq!(&encoded[..4], &6u32.to_be_bytes());
    }
}

#[cfg(test)]
mod coastal_contract_tests {
    use super::*;
    #[test]
    fn reversed_authored_shore_builds_the_same_water_facing_native_lane() {
        let mut draft=super::super::map_editor::defaults(523);
        draft.side_meters=2048.;draft.cities[0].size=2048.;draft.sea_level=-200.;
        draft.generation.native_heights=true;
        draft.routes.truncate(1);
        draft.routes[0].smooth=Some(false);draft.routes[0].snap_to_ground=Some(false);
        draft.routes[0].vertices=vec![[-900.,0.,-190.],[-500.,0.,-190.]];
        draft.routes.push(Route{id:"shore-auto".into(),kind:"shore".into(),smooth:Some(false),manual_elevation: None, snap_to_ground:Some(false),vertices:vec![[24.,-500.,-193.],[24.,0.,-193.],[24.,500.,-193.]]});
        let side=256;let rpm=super::super::map_editor_terrain::raw_per_meter(&draft);
        let heights:Vec<_>=(0..side*side).map(|i|(((if i%side<128 {-190.}else{-230.})+1024.)*rpm).round() as u16).collect();
        let build=|d:&Draft| {
            let mut compiled=compile(d,&heights).unwrap();let mut field=heights.clone();
            roadbed_compiled(d,&mut compiled,&mut field);
            transport_routes(d,&compiled,&field).unwrap()
        };
        let forward=build(&draft);draft.routes[1].vertices.reverse();let reverse=build(&draft);
        let shore=|lanes:Vec<sc_map::transport::Route>|lanes.into_iter().filter(|r|r.entry_id==SHIPPING_SHORE).map(|r|r.vertices).collect::<Vec<_>>();
        assert_eq!(shore(forward),shore(reverse));
    }
}
