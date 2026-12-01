//! Resolve opt-in ground, bridge and tunnel lanes against the packaged height grid.
//! Old documents keep authored Z; new lanes explicitly opt in.
use super::map_editor::{Draft, Route};
use sc_map::transport::{
    HIGHWAY_BRIDGE, HIGHWAY_GROUND, HIGHWAY_TUNNEL, RAIL_BRIDGE, RAIL_GROUND, RAIL_TUNNEL,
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
        ("rail", SpanKind::Bridge) => RAIL_BRIDGE,
        ("rail", SpanKind::Tunnel) => RAIL_TUNNEL,
        (_, SpanKind::Ground) => HIGHWAY_GROUND,
        (_, SpanKind::Bridge) => HIGHWAY_BRIDGE,
        (_, SpanKind::Tunnel) => HIGHWAY_TUNNEL,
    }
}

fn border_distance_xy(draft: &Draft, x: f32, y: f32) -> f32 {
    if let Some(city) = draft.cities.first() {
        let (w, h) = city.extent();
        let dx = ((f64::from(x) - city.x).abs() - w / 2.0).abs();
        let dy = ((f64::from(y) - city.y).abs() - h / 2.0).abs();
        dx.min(dy) as f32
    } else {
        let half = (draft.side_meters / 2.0) as f32;
        (x.abs() - half).abs().min((y.abs() - half).abs())
    }
}

#[derive(Clone, Copy)]
struct ProfileParams {
    g_max: f32,
    lat_half: f32,
    bridge_water_clearance: f32,
    viaduct_height: f32,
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
            g_max: 0.028,
            lat_half: 6.0,
            bridge_water_clearance: 9.0,
            viaduct_height: 5.5,
            max_ground_cut: 4.5,
            max_ground_fill: 5.5,
            tunnel_enter_cover: 12.0,
            tunnel_portal_cover: 5.5,
            target_ground_chord: 128.0,
            target_struct_chord: 112.0,
            min_chord: 64.0,
        }
    } else {
        ProfileParams {
            g_max: 0.058,
            lat_half: 14.0,
            bridge_water_clearance: 10.0,
            viaduct_height: 6.0,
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

    // Reserve ground approach zones at CityBox border portals so Road/Rail Portals always bind to dry ground.
    let start_on_border = border_distance_xy(draft, xy[0][0], xy[0][1]) <= 64.0;
    let end_on_border = border_distance_xy(draft, xy[n_stations][0], xy[n_stations][1]) <= 64.0;
    let guard_stations = if length >= 400.0 {
        ((160.0 / ds).ceil() as usize).min(n_stations / 3)
    } else if length >= 192.0 {
        ((80.0 / ds).ceil() as usize).min(n_stations / 3)
    } else {
        0
    };
    let is_guarded = |k: usize| -> bool {
        (start_on_border && k <= guard_stations)
            || (end_on_border && k + guard_stations >= n_stations)
    };

    let wet: Vec<bool> = (0..=n_stations)
        .map(|k| !is_guarded(k) && t_min[k] < sea + 0.5)
        .collect();

    let mut span = vec![SpanKind::Ground; n_stations + 1];

    // 1. Water crossings -> Bridge, dilated by 3 stations (24 m) onto dry banks.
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

    // 2. Mountain ridges -> Tunnel where grade-limited ground climb leaves deep overburden.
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
        z_ground_climb[k] = z_ground_climb[k].min(z_ground_climb[k - 1] + p.g_max * ds);
    }
    for k in (0..n_stations).rev() {
        z_ground_climb[k] = z_ground_climb[k].min(z_ground_climb[k + 1] + p.g_max * ds);
    }
    // Also detect broad steep-sided ridges via a half-grade regional baseline.
    let mut z_valley = z_ground_climb.clone();
    for k in 1..=n_stations {
        z_valley[k] = z_valley[k].min(z_valley[k - 1] + 0.45 * p.g_max * ds);
    }
    for k in (0..n_stations).rev() {
        z_valley[k] = z_valley[k].min(z_valley[k + 1] + 0.45 * p.g_max * ds);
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
            if ((z_out - z_in).abs() / bore_len) <= p.g_max * 1.15 {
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

    // 3. Minimum span lengths, hysteresis merging, and viaduct extension for tall bridge approaches.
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
            while look <= n_stations && look - end <= merge_gap && span[look] == SpanKind::Ground && !is_guarded(look) {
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

    // 4. Longitudinal elevation profile z(s) with slope-cone lower envelope + viaduct promotion.
    let mut lo = vec![0.0f32; n_stations + 1];
    for idx in 0..=n_stations {
        lo[idx] = match span[idx] {
            SpanKind::Bridge if wet[idx] => sea + p.bridge_water_clearance,
            // Only an actual water crossing can demand an elevated rail approach.
            // Propagating dry ridge elevations would turn neighbouring valleys into viaducts.
            _ if route_kind == "rail" => sea + 2.5,
            SpanKind::Bridge => t_center[idx].max(sea + 3.0),
            SpanKind::Ground => (t_center[idx] - p.max_ground_cut).max(sea + 2.5),
            SpanKind::Tunnel => sea + 2.5,
        };
    }
    // Propagate wet bridge clearance smoothly onto approaches at <= g_max.
    for idx in 1..=n_stations {
        lo[idx] = lo[idx].max(lo[idx - 1] - p.g_max * ds);
    }
    for idx in (0..n_stations).rev() {
        lo[idx] = lo[idx].max(lo[idx + 1] - p.g_max * ds);
    }
    // Promote tall approach fills (> viaduct_height above terrain) to Bridge viaducts outside portal guard.
    for idx in 0..=n_stations {
        if span[idx] == SpanKind::Ground
            && !is_guarded(idx)
            && lo[idx] - t_center[idx] > p.viaduct_height
        {
            span[idx] = SpanKind::Bridge;
        }
    }

    let mut hi = vec![f32::INFINITY; n_stations + 1];
    let mut z = vec![0.0f32; n_stations + 1];
    for idx in 0..=n_stations {
        z[idx] = match span[idx] {
            SpanKind::Ground => (t_center[idx]).clamp(lo[idx], (t_center[idx] + p.max_ground_fill).max(lo[idx])),
            SpanKind::Bridge => lo[idx].max(if wet[idx] {
                sea + p.bridge_water_clearance
            } else {
                t_center[idx].max(sea + 3.0)
            }),
            SpanKind::Tunnel => lo[idx],
        };
    }

    // Interpolate straight bore chords across Tunnel spans and set roof cover upper bounds.
    let mut idx = 0usize;
    while idx <= n_stations {
        if span[idx] != SpanKind::Tunnel {
            if span[idx] == SpanKind::Ground {
                if route_kind == "rail" {
                    lo[idx] = t_center[idx].max(lo[idx]);
                    hi[idx] = lo[idx];
                } else {
                    hi[idx] = (t_center[idx] + p.max_ground_fill).max(lo[idx]);
                }
            }
            idx += 1;
            continue;
        }
        let mut end = idx;
        while end + 1 <= n_stations && span[end + 1] == SpanKind::Tunnel {
            end += 1;
        }
        let z_a = t_center[idx].max(lo[idx]).max(sea + 3.0);
        let z_b = t_center[end].max(lo[end]).max(sea + 3.0);
        for m in idx..=end {
            let frac = if end > idx {
                (m - idx) as f32 / (end - idx) as f32
            } else {
                0.0
            };
            let chord_z = z_a + frac * (z_b - z_a);
            if m > idx + 1 && m + 1 < end {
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

    // Smooth vertical curves while enforcing [lo, hi] and |dz/ds| <= g_max.
    let mut scratch = z.clone();
    for _ in 0..16 {
        scratch[0] = z[0];
        scratch[n_stations] = z[n_stations];
        for m in 1..n_stations {
            scratch[m] = (0.25 * z[m - 1] + 0.5 * z[m] + 0.25 * z[m + 1]).clamp(lo[m], hi[m]);
        }
        z.copy_from_slice(&scratch);
        for m in 1..=n_stations {
            z[m] = z[m]
                .clamp(z[m - 1] - p.g_max * ds, z[m - 1] + p.g_max * ds)
                .clamp(lo[m], hi[m].max(lo[m]));
        }
        for m in (0..n_stations).rev() {
            z[m] = z[m]
                .clamp(z[m + 1] - p.g_max * ds, z[m + 1] + p.g_max * ds)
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
        }

        if route.snap_to_ground == Some(true)
            && ["road", "highway", "rail"].contains(&route.kind.as_str())
        {
            let total_len: f32 = route
                .vertices
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();

            if matches!(route.kind.as_str(), "highway" | "rail") && total_len >= 48.0 {
                let spans = solve_highway_or_rail(
                    draft,
                    heights,
                    side,
                    &route.kind,
                    &route.vertices,
                    total,
                )?;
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
            (8.0f32, 24.0f32)
        } else {
            (18.0f32, 46.0f32)
        };
        let n_spans = item.spans.len();
        for (s_idx, span) in item.spans.iter().enumerate() {
            if span.kind != SpanKind::Ground || span.vertices.len() < 2 {
                continue;
            }
            let prev_is_struct = s_idx > 0 && item.spans[s_idx - 1].kind != SpanKind::Ground;
            let next_is_struct =
                s_idx + 1 < n_spans && item.spans[s_idx + 1].kind != SpanKind::Ground;

            let n_segs = span.vertices.len() - 1;
            let mut seg_s0 = 0.0f32;
            let total_span_len: f32 = span
                .vertices
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();

            for (seg_idx, pair) in span.vertices.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = (dx * dx + dy * dy).max(1e-4);
                let seg_len = len2.sqrt();
                let grid = |v: f32| ((v + half) / cell).clamp(0.0, (side - 1) as f32) as usize;
                let pad = w_outer + 2.0;

                for y in grid(a[1].min(b[1]) - pad)..=grid(a[1].max(b[1]) + pad) {
                    for x in grid(a[0].min(b[0]) - pad)..=grid(a[0].max(b[0]) + pad) {
                        let (px, py) = (x as f32 * cell - half - a[0], y as f32 * cell - half - a[1]);
                        let raw_proj = (px * dx + py * dy) / seg_len;

                        // Prevent circular end-cap from spilling past Bridge/Tunnel transitions!
                        if seg_idx == 0 && prev_is_struct && raw_proj < -6.0 {
                            continue;
                        }
                        if seg_idx + 1 == n_segs && next_is_struct && raw_proj > seg_len + 6.0 {
                            continue;
                        }

                        let t = (raw_proj / seg_len).clamp(0.0, 1.0);
                        let d = (px - t * dx).hypot(py - t * dy);
                        if d >= w_outer {
                            continue;
                        }
                        let w_lat = 1.0 - smootherstep((d - w_flat) / (w_outer - w_flat));
                        let mut w_long = 1.0f32;
                        let s_along = seg_s0 + raw_proj;
                        if prev_is_struct {
                            w_long = w_long.min(smootherstep((s_along + 6.0) / 22.0));
                        }
                        if next_is_struct {
                            let rem = total_span_len - s_along;
                            w_long = w_long.min(smootherstep((rem + 6.0) / 22.0));
                        }
                        let weight = w_lat * w_long;
                        if weight <= 1e-4 {
                            continue;
                        }
                        let target_z = (a[2] + t * (b[2] - a[2])).max(sea_floor);
                        let slot = &mut best_grade[y * side + x];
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
}

/// Convert compiled routes into native `EcoPathSet` v6 routes (`Ground`, `Bridge`, `Tunnel`),
/// preventing unintended 3D vertex collisions across unrelated non-shore routes.
pub(crate) fn transport_routes(
    draft: &Draft,
    compiled: &[CompiledRoute],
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
            if !is_water_lane {
                let v_len = verts.len();
                for (v_idx, v) in verts.iter_mut().enumerate() {
                    let is_shared_prev = s_idx > 0 && v_idx == 0;
                    if is_shared_prev {
                        continue;
                    }
                    let mut key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
                    while occupied.contains(&key) {
                        v[2] = f32::from_bits(v[2].to_bits().wrapping_add(1));
                        key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
                    }
                    occupied.insert(key);
                    let _ = v_len;
                }
            }
            out.push(sc_map::transport::Route {
                entry_id: span.entry_id,
                vertices: verts,
            });
        }
    }
    if !out
        .iter()
        .any(|route| sc_map::transport::is_highway_entry(route.entry_id))
    {
        return Err("mapEditor.highwayRequired".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let encoded = transport_routes(&loaded, &compiled_list).unwrap();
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
        let terrain = super::super::map_editor_terrain::terrain(&root, &loaded).unwrap();
        let resolved = resolve(&loaded, &terrain.heights).unwrap();
        let preview =
            super::super::map_editor::preview(&root, &serde_json::json!({"draft": loaded})).unwrap();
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
    fn snapped_rail_follows_a_dry_valley_to_its_endpoint() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.routes.truncate(1);
        let route = &mut draft.routes[0];
        route.kind = "rail".into();
        route.snap_to_ground = Some(true);
        route.vertices = vec![[-512., 0., 0.], [0., 0., 0.]];
        let side = 1024;
        let heights: Vec<u16> = (0..side * side).map(|i| {
            let x = (i % side) as f32 * 8. - 4096.;
            ((200. + (-x * 0.12).clamp(0., 60.)) * 32.) as u16
        }).collect();
        let routes = compile(&draft, &heights).unwrap();
        for span in &routes[0].spans {
            assert_ne!(span.entry_id, RAIL_BRIDGE);
            if span.entry_id == RAIL_GROUND {
                for &[x, y, z] in &span.vertices {
                    assert!((z - sample_height(&draft, &heights, side, x, y)).abs() < 0.1);
                }
            }
        }
        assert_eq!(routes[0].spans.last().unwrap().entry_id, RAIL_GROUND);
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
        assert!(compiled[1].spans.iter().any(|s| s.entry_id == RAIL_BRIDGE));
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
        let native_routes = transport_routes(&draft, &compiled).unwrap();
        let bytes = sc_map::transport::encode_paths(&native_routes).unwrap();
        assert_eq!(&bytes[..4], &6u32.to_be_bytes());
    }

    #[test]
    fn san_diego_v6_csv_portal_tangent_bay_bridge_and_chord_spacing() {
        let csv = include_str!("../../docs/re/san-diego-v6-highway-points.csv");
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

        let native_routes = transport_routes(&draft, &compiled).unwrap();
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
}
