//! SP::RegisterModel / SP::CreateBoxMesh (SimCity-dev-ida.c:338359-396,
//! 409045-113). This is an explicit engine resource. Never substitute it for
//! a missing mesh, collision bounds, missing script state or unknown primitive.
use super::*;
use crate::properties::Key;

pub(super) fn is_box(k: &Key) -> bool {
    k.type_id == 0 && k.group == 0xd94352ed && k.instance == 0x2099b900
}

pub(super) fn box_mesh(
    model: ResourceId,
    package_index: usize,
    props: &PropertyFile,
    remaining: &mut usize,
) -> Result<Batch, Missing> {
    let err = Missing::Geometry(model);
    if !LOD_MODEL_HASHES
        .iter()
        .any(|&h| matches!(props.get(h).and_then(|v|v.scalar()),Some(Value::Key(k)) if is_box(k)))
    {
        return Err(err);
    }
    // cModelWorld::UpdateFromPropList, 438190-231. Bake the internal
    // transform before the saved unit pose, including the scaled offset.
    let scale = match props.get(0xfba611).map(|v| v.scalar()) {
        None => 1.,
        Some(Some(Value::Float(v))) if v.is_finite() && *v > 0. => *v,
        _ => return Err(err),
    };
    let vector = |h| match props.get(h).map(|v| v.scalar()) {
        None => Ok([0.; 3]),
        Some(Some(Value::Vector3(v))) if v.iter().all(|n| n.is_finite()) => Ok(*v),
        _ => Err(err),
    };
    if vector(0xfba613)? != [0.; 3] {
        return Err(err);
    }
    let center = vector(0xfba610)?.map(|x| x * scale);
    let vertices: Vec<Point> = (0..8)
        .map(|i| {
            std::array::from_fn(|j| center[j] + if i & (1 << j) == 0 { -scale } else { scale })
        })
        .collect();
    if vertices.iter().flatten().any(|v| !v.is_finite()) {
        return Err(err);
    }
    let indices = [
        [1, 3, 7, 5],
        [0, 4, 6, 2],
        [2, 6, 7, 3],
        [0, 1, 5, 4],
        [4, 5, 7, 6],
        [0, 2, 3, 1],
    ]
    .into_iter()
    .flat_map(|[a, b, c, d]| [a, b, c, a, c, d])
    .collect();
    *remaining = remaining.checked_sub(8 + 12).ok_or(Missing::Budget)?;
    Ok(Batch {
        model,
        package_index,
        vertices,
        indices,
        local: Bounds {
            center,
            extent: [scale; 3],
        },
        instances: vec![],
    })
}

#[test]
fn builtin_is_explicit_scaled_and_budgeted() {
    use crate::properties::{Kind, PropType, Property};
    let mut props = PropertyFile::default();
    let mut add = |hash, prop_type, value| {
        props.values.push(Property {
            hash,
            prop_type,
            kind: Kind::Scalar(value),
            encoding: Default::default(),
        })
    };
    let key = Key {
        group: 0xd94352ed,
        instance: 0x2099b900,
        type_id: 0,
    };
    add(LOD_MODEL_HASHES[0], PropType::Key, Value::Key(key));
    add(0xfba611, PropType::Float, Value::Float(2.));
    add(0xfba610, PropType::Vector3, Value::Vector3([0., 0., 3.]));
    let model = ResourceId {
        type_id: PROP,
        group: 1,
        instance: 2,
    };
    let mut budget = 20;
    assert!(matches!(
        box_mesh(model, 0, &props, &mut 19),
        Err(Missing::Budget)
    ));
    let b = box_mesh(model, 0, &props, &mut budget).unwrap();
    assert_eq!(budget, 0);
    assert_eq!(b.indices.len(), 36);
    assert_eq!(b.vertices[0], [-2., -2., 4.]);
    assert_eq!(b.vertices[7], [2., 2., 8.]);
    props.values.remove(0);
    assert!(box_mesh(model, 0, &props, &mut 20).is_err());
}
