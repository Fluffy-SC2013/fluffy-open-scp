use super::{
    CreationAnchor,
    related::{RelatedIndex, Resolution},
};
use crate::{
    ResourceId,
    properties::{Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Value},
};
fn id(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0x00B1B104,
        group,
        instance,
    }
}
fn key(target: ResourceId) -> Value {
    Value::Key(Key {
        type_id: 0,
        group: target.group,
        instance: target.instance,
    })
}
fn p(hash: u32, kind: Kind) -> Property {
    Property {
        hash,
        prop_type: PropType::Key,
        kind,
        encoding: PropertyEncoding::default(),
    }
}
fn file(values: Vec<Property>) -> PropertyFile {
    PropertyFile {
        claimed_count: values.len() as u32,
        values,
    }
}
fn fixture() -> (
    Vec<(ResourceId, PropertyFile)>,
    Vec<ResourceId>,
    Vec<CreationAnchor>,
) {
    let unit = id(0x61EFC000, 1);
    let lot = id(0x61F0C000, 2);
    let state = id(0x61F0C000, 3);
    let child = id(0x77777777, 4);
    (
        vec![
            (unit, file(vec![p(0x08E17ED7, Kind::Scalar(key(lot)))])),
            (
                lot,
                file(vec![
                    p(0x0CA5CF4A, Kind::Array(vec![key(lot), key(state)])),
                    p(
                        0x0CA5CF4B,
                        Kind::Array(vec![key(id(0, 10)), key(id(0, 11))]),
                    ),
                ]),
            ),
            (state, file(vec![])),
            (child, file(vec![p(0x00B2CCCB, Kind::Scalar(key(state)))])),
        ],
        vec![unit],
        vec![CreationAnchor {
            unit,
            source: id(0x12345678, 5),
        }],
    )
}
#[test]
fn arbitrary_groups_and_inherited_visual_variants_use_explicit_state_membership() {
    let (files, units, anchors) = fixture();
    let index = RelatedIndex::new(files, &units, &anchors);
    for input in [
        units[0],
        id(0x61F0C000, 2),
        id(0x61F0C000, 3),
        id(0x77777777, 4),
    ] {
        assert!(matches!(index.resolve(input),Resolution::Resolved{unit,..} if unit==units[0]));
    }
}
#[test]
fn shared_graphics_remain_ambiguous_and_missing_or_cyclic_inputs_are_distinct() {
    let (mut files, mut units, mut anchors) = fixture();
    let second = id(0x22222222, 8);
    files.push((second, files[0].1.clone()));
    units.push(second);
    anchors.push(CreationAnchor {
        unit: second,
        source: id(0, 9),
    });
    let cycle = id(0x11111111, 12);
    files.push((cycle, file(vec![p(0x00B2CCCB, Kind::Scalar(key(cycle)))])));
    let index = RelatedIndex::new(files, &units, &anchors);
    assert!(
        matches!(index.resolve(id(0x61F0C000,3)),Resolution::Ambiguous{units}if units.len()==2)
    );
    assert_eq!(index.resolve(cycle), Resolution::InvalidInheritance(cycle));
    assert!(matches!(index.resolve(id(0, 404)), Resolution::Missing(_)));
}
#[test]
fn assembled_components_are_anchored_without_promoting_generic_parent_templates() {
    let parent = id(1, 1);
    let child = id(2, 2);
    let template = id(3, 3);
    let index = RelatedIndex::new(
        vec![
            (
                parent,
                file(vec![p(0x07E0AD0A, Kind::Array(vec![key(child)]))]),
            ),
            (
                child,
                file(vec![p(0x00B2CCCB, Kind::Scalar(key(template)))]),
            ),
            (template, file(vec![])),
        ],
        &[parent, child, template],
        &[CreationAnchor {
            unit: parent,
            source: id(4, 4),
        }],
    );
    assert!(matches!(index.resolve(child),Resolution::Resolved{unit,..}if unit==child));
    assert_eq!(index.resolve(template), Resolution::Unmapped);
}
#[test]
fn malformed_state_tables_never_grant_reverse_ownership() {
    let (mut files, units, anchors) = fixture();
    files[1].1.values[1] = p(
        0x0CA5CF4B,
        Kind::Array(vec![key(id(0, 10)), key(id(0, 10))]),
    );
    let index = RelatedIndex::new(files, &units, &anchors);
    assert_eq!(index.resolve(id(0x61F0C000, 3)), Resolution::Unmapped);
}

#[test]
fn symbolic_state_groups_are_relative_and_never_global_instance_searches() {
    let (mut files, units, anchors) = fixture();
    files[1].1.values[0] = p(0x0CA5CF4A, Kind::Array(vec![key(id(0, 2)), key(id(0, 3))]));
    let unrelated = id(0x99999999, 3);
    files.push((unrelated, file(vec![])));
    let index = RelatedIndex::new(files, &units, &anchors);
    assert!(
        matches!(index.resolve(id(0x61F0C000,3)),Resolution::Resolved{unit,..}if unit==units[0])
    );
    assert_eq!(index.resolve(unrelated), Resolution::Unmapped);
}

#[test]
fn explicit_connected_unit_scalar_anchors_child_without_promoting_parent() {
    let parent = id(1, 1);
    let child = id(2, 2);
    let index = RelatedIndex::new(
        vec![
            (parent, file(vec![p(0x07E0AD08, Kind::Scalar(key(child)))])),
            (child, file(vec![])),
        ],
        &[parent, child],
        &[],
    );
    assert!(matches!(index.resolve(child),Resolution::Resolved{unit,..}if unit==child));
    assert_eq!(index.resolve(parent), Resolution::Unmapped);
}

#[test]
fn zoning_parameters_do_not_promote_shared_prototypes_to_growth_bodies() {
    let prototype = id(1, 1);
    let unit = id(2, 2);
    let graphics = id(3, 3);
    let index = RelatedIndex::new(
        vec![
            (
                prototype,
                file(vec![p(0x092F9CB4, Kind::Scalar(key(id(0, 5))))]),
            ),
            (
                unit,
                file(vec![
                    p(0x00B2CCCB, Kind::Scalar(key(prototype))),
                    p(0x08E17ED7, Kind::Scalar(key(graphics))),
                ]),
            ),
            (graphics, file(vec![])),
        ],
        &[prototype, unit],
        &[],
    );
    assert_eq!(index.resolve(prototype), Resolution::Unmapped);
    assert!(matches!(index.resolve(graphics),Resolution::Resolved{unit:owner,..}if owner==unit));
}
