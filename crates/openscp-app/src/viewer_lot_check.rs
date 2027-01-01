//! Geometry checks for the native source viewer. Source properties and the
//! editor/export document always keep their original values.
use super::Matrix;
use sc_properties::{LotEditorDocument as Lot, LotUnit, PropertyFile, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub placement: Option<Matrix>,
    pub size: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owner {
    pub placement: Option<Matrix>,
    pub size: Option<[f32; 2]>,
    pub offset: Option<[f32; 2]>,
    pub mask: Option<u32>,
    pub parcel: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub size: bool,
    pub mask: bool,
    pub placement: bool,
}

impl Local {
    pub fn read(props: &PropertyFile) -> Self {
        Self {
            size: props.get(sc_properties::LOT_SIZE_HASH).is_some(),
            mask: props.get(sc_properties::LOT_MASK_HASH).is_some(),
            placement: props.get(sc_properties::LOT_PLACEMENT_HASH).is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Overflow {
    pub props: usize,
    pub furthest: f32,
    pub model: f32,
}

fn bounds(doc: &Lot) -> Option<[[f32; 2]; 2]> {
    let p = doc.properties.get(0x00F9_EFBA)?;
    let Value::BoundingBox { min, max } = p.scalar().or_else(|| p.array()?.first())? else {
        return None;
    };
    (min.iter().chain(max).all(|v| v.is_finite()) && min[0] <= max[0] && min[1] <= max[1])
        .then_some([[min[0], min[1]], [max[0], max[1]]])
}

/// Exclude high-mounted signs and roof ornaments from the ground footprint.
pub fn anchors(units: &[LotUnit]) -> impl Iterator<Item = [f32; 2]> + '_ {
    units.iter().filter_map(|u| {
        let LotUnit::Prop {
            transform: Some(t), ..
        } = u
        else {
            return None;
        };
        let [x, y, z] = [t.matrix[9], t.matrix[10], t.matrix[11]];
        (x.is_finite() && y.is_finite() && z.is_finite() && z <= 1.).then_some([x, y])
    })
}

// cUnitLotEntry::FillFromProps reads these independently of the painted
// LotOverlayBox (0x0CCB7FC8). Zero means no declared extent on this axis.
pub(super) fn parcel(properties: &PropertyFile) -> [f32; 2] {
    [0x0BBB_CDED, 0x0BBB_CE2A].map(|hash| {
        match properties
            .get(hash)
            .and_then(|v| v.scalar().or_else(|| v.array()?.first()))
        {
            Some(Value::Float(value)) if value.is_finite() && *value > 0. => *value,
            _ => 0.,
        }
    })
}

impl Frame {
    // The drawing code places the quad with P^-1 * T(offset). Test anchors
    // in the opposite direction, including rotated lots, in metres.
    pub fn local(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b] = self.placement.map_or([x, y], |m| {
            [x * m[0] + y * m[3] + m[9], x * m[1] + y * m[4] + m[10]]
        });
        [a - self.offset[0], b - self.offset[1]]
    }

    pub fn excess(self, point: [f32; 2]) -> f32 {
        let [x, y] = self.local(point);
        (x.abs() - self.size[0] * 0.5)
            .max(y.abs() - self.size[1] * 0.5)
            .max(0.)
    }

    pub fn measure(self, anchors: &[[f32; 2]], corners: &[[f32; 2]]) -> Overflow {
        let mut out = Overflow::default();
        for &p in anchors {
            let d = self.excess(p);
            out.props += usize::from(d > 0.001);
            out.furthest = out.furthest.max(d);
        }
        for &p in corners {
            out.model = out.model.max(self.excess(p));
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Check {
    pub before: Frame,
    pub after: Frame,
    pub estimated: bool,
    pub parcel: [f32; 2],
}

pub fn inspect(
    doc: &Lot,
    local: Local,
    units: &[LotUnit],
    size: [f32; 2],
    owner: Option<Owner>,
) -> Check {
    let bbox = bounds(doc);
    let offset = doc
        .lot_offset
        .or_else(|| bbox.map(|[a, b]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]))
        .unwrap_or_default();
    let matrix = doc
        .placement
        .as_ref()
        .and_then(|v| Matrix::try_from(v.matrix.as_slice()).ok());
    let before = Frame {
        size,
        offset,
        placement: matrix.or_else(|| owner?.placement),
    };
    let anchors = anchors(units).collect::<Vec<_>>();
    let corners = bbox.map(|[[l, b], [r, t]]| [[l, b], [r, b], [r, t], [l, t]]);
    let corners = corners.as_ref().map_or(&[][..], |c| c.as_slice());
    let previous = before.measure(&anchors, corners);
    let mut after = before;
    if let Some(parent) = owner {
        // The state table belongs to a specific building. Its non-simulation
        // placement takes precedence over defaults from generic parent lists.
        // Prefer coherent frames; do not graft a different texture's size
        // and origin onto an explicitly painted state.
        let shared = !local.mask || parent.mask == doc.lot_mask.as_ref().map(|k| k.instance);
        let candidate = Frame {
            placement: parent.placement.or(matrix),
            size: parent
                .size
                .filter(|_| shared || !local.size)
                .unwrap_or(size),
            offset: parent.offset.filter(|_| shared).unwrap_or(offset),
        };
        let trigger = candidate.measure(&anchors, corners);
        if trigger.props <= previous.props
            && trigger.furthest <= previous.furthest + 0.001
            && (trigger.props < previous.props
                || trigger.furthest < previous.furthest
                || trigger.model < previous.model
                || (!local.placement
                    && matrix.is_some()
                    && shared
                    && trigger.model <= previous.model))
        {
            after = candidate;
        }
    }
    // A generic inherited background can be smaller than the model (e.g.
    // minimum zoning frontage). Without a dedicated mask or dimensions, fit
    // the preview to the model and prop footprint, keeping its native origin.
    let mut parcel = parcel(&doc.properties);
    if let Some(owner) = owner {
        for (extent, declared) in parcel.iter_mut().zip(owner.parcel) {
            if declared > 0. {
                *extent = declared
            }
        }
    }
    let mut estimated = false;
    if !local.size && !local.mask && owner.is_none_or(|o| o.size.is_none()) {
        for (extent, declared) in after.size.iter_mut().zip(parcel) {
            if declared > *extent {
                *extent = declared;
                estimated = true;
            }
        }
        for &point in corners.iter().chain(&anchors) {
            let p = after.local(point);
            for (extent, x) in after.size.iter_mut().zip(p) {
                if x.is_finite() && x.abs() * 2. > *extent + 0.001 {
                    *extent = x.abs() * 2.;
                    estimated = true;
                }
            }
        }
    }
    Check {
        before,
        after,
        estimated,
        parcel,
    }
}
