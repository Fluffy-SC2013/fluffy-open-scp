/// Join a drawn shore endpoint within one Eco cell of a shipping lane.
/// Split the main lane so EcoPathSet records the exact shared junction.
pub fn join_shore(routes: &mut Vec<crate::transport::Route>) {
    const SHIPPING: u32 = 0xf2c46aa3;
    const SHORE: u32 = 0x04f90ccd;
    for index in 0..routes.len() {
        if routes[index].entry_id != SHORE || routes[index].vertices.len() < 2 {
            continue;
        }
        for end in [0, routes[index].vertices.len() - 1] {
            let p = routes[index].vertices[end];
            let mut best = None;
            for (lane, r) in routes
                .iter()
                .enumerate()
                .filter(|(_, r)| r.entry_id == SHIPPING)
            {
                for (j, pair) in r.vertices.windows(2).enumerate() {
                    let (a, b) = (pair[0], pair[1]);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let len = dx * dx + dy * dy;
                    if len == 0. {
                        continue;
                    }
                    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0., 1.);
                    let q = if t == 0. {
                        a
                    } else if t == 1. {
                        b
                    } else {
                        std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
                    };
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if d <= 16.
                        && (q[2] - p[2]).abs() < 1.
                        && best.as_ref().is_none_or(|(prev, _, _, _)| d < *prev)
                    {
                        best = Some((d, lane, j, q));
                    }
                }
            }
            if let Some((_, lane, j, q)) = best {
                routes[index].vertices[end] = q;
                let points = &mut routes[lane].vertices;
                let cut = if points[j] == q {
                    j
                } else if points[j + 1] == q {
                    j + 1
                } else {
                    points.insert(j + 1, q);
                    j + 1
                };
                if cut > 0 && cut + 1 < points.len() {
                    let tail = points[cut..].to_vec();
                    points.truncate(cut + 1);
                    routes.push(crate::transport::Route {
                        entry_id: SHIPPING,
                        vertices: tail,
                    });
                }
            }
        }
    }
}
