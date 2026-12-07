//! Bounded retail (5/2/14) writer for explicitly supported resource rules.
//! Refuses unrecovered policies and commands before producing any bytes.
//! Field layout follows dbpf/erz.rs and unit_rule_resource_bridge.py.
use crate::er2::{Instruction, Numeric, Program, Quantity, Scope};
use crate::source::Site;
#[derive(Debug, Clone)]
pub struct EncodingError {
    pub site: Site,
    pub reason: String,
}
fn scope(s: Scope) -> usize {
    match s {
        Scope::Local => 0,
        Scope::Agent | Scope::Nearby | Scope::Connected => 1,
        Scope::Map => 2,
        Scope::Global => 3,
    }
}
fn be(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}
pub fn encode_retail(program: &Program) -> Result<Vec<u8>, EncodingError> {
    let mut pool = vec![];
    let mut records = vec![];
    let mut identities = std::collections::HashSet::new();
    for rule in &program.rules {
        let fail = |reason: &str| EncodingError {
            site: rule.site.clone(),
            reason: reason.into(),
        };
        if rule.global {
            return Err(fail("globalRule native encoding not recovered"));
        }
        if rule.name.id != crate::er2::symbol_id(&rule.name.name)
            || !identities.insert(rule.name.id)
        {
            return Err(fail("invalid or duplicate rule identity"));
        }
        let mut words = [0u32; 36];
        words[0] = rule.name.id;
        for slot in [2, 3, 5, 7, 9, 11, 13, 20, 24, 31] {
            words[slot] = u32::MAX;
        }
        let mut operations: [Vec<(u32, i32, i32)>; 4] = std::array::from_fn(|_| vec![]);
        let mut dynamic = Vec::<[u8; 8]>::new();
        let mut apply = false;
        let mut second = None;
        for command in &rule.body {
            match &command.instruction {
                Instruction::ApplyCount {
                    minimum: Numeric::Integer(min),
                    maximum: Numeric::Integer(max),
                } => {
                    if *min < 0 || min > max {
                        return Err(fail("invalid explicit application bounds"));
                    }
                    words[15] = *min as u32;
                    words[16] = *max as u32;
                    apply = true;
                }
                Instruction::ResourceBounded => {
                    words[15] = 0;
                    words[16] = 0;
                    apply = true;
                }
                Instruction::Resource {
                    scope: s,
                    resource,
                    verb,
                    quantity,
                } => {
                    let index = scope(*s);
                    if index == 1 {
                        if second.is_some_and(|p| p != *s) {
                            return Err(fail("mixed agent/connected/nearby physical scope"));
                        }
                        second = Some(*s);
                    }
                    let list = &mut operations[index];
                    let slot = if let Some(i) = list.iter().position(|v| v.0 == resource.id) {
                        i
                    } else {
                        list.push((resource.id, 0, 0));
                        list.len() - 1
                    };
                    let (_, input, output) = &mut list[slot];
                    match quantity {
                        Quantity::Integer(n) => match verb.as_str() {
                            "in" => *input = *n,
                            "out" => *output = *n,
                            "is" => {
                                *input = *n;
                                *output = !*n;
                            }
                            "atleast" => {
                                *input = *n;
                                *output = *n;
                            }
                            "atmost" => {
                                *input = 0;
                                *output = !*n;
                            }
                            _ => return Err(fail("unknown resource verb")),
                        },
                        Quantity::BinRead {
                            resource: source,
                            scope: s,
                            remaining_capacity,
                        } => {
                            let slot = u16::try_from(slot)
                                .map_err(|_| fail("too many resource operations"))?;
                            let mode = match verb.as_str() {
                                "in" => 0,
                                "out" => 2,
                                "atmost" => 3,
                                "atleast" => 4,
                                "is" => 5,
                                _ => return Err(fail("unknown dynamic resource verb")),
                            };
                            let mut raw = [0u8; 8];
                            raw[0] = scope(*s) as u8 | if *remaining_capacity { 16 } else { 0 };
                            raw[1] = index as u8 | mode << 4;
                            raw[2..4].copy_from_slice(&slot.to_le_bytes());
                            raw[4..8].copy_from_slice(&source.id.to_le_bytes());
                            dynamic.push(raw);
                        }
                        Quantity::External(_) => return Err(fail("unresolved quantity")),
                    }
                }
                _ => {
                    return Err(EncodingError {
                        site: command.site.clone(),
                        reason: "native encoding for this instruction is not recovered".into(),
                    });
                }
            }
        }
        if !apply {
            return Err(fail(
                "implicit maximum application policy is not recovered; explicit applyCount required",
            ));
        }
        words[1] |= match second {
            Some(Scope::Agent) => 0x02000000,
            Some(Scope::Connected) => 0x80000000,
            _ => 0,
        };
        for (index, list) in operations.iter().enumerate() {
            if !list.is_empty() {
                words[3 + index * 2] =
                    u32::try_from(pool.len()).map_err(|_| fail("pool too large"))?;
                words[4 + index * 2] = list.len() as u32;
                for (id, input, output) in list {
                    pool.extend_from_slice(&id.to_le_bytes());
                    pool.extend_from_slice(&input.to_le_bytes());
                    pool.extend_from_slice(&output.to_le_bytes());
                }
            }
        }
        if !dynamic.is_empty() {
            words[11] = u32::try_from(pool.len()).map_err(|_| fail("pool too large"))?;
            words[12] = dynamic.len() as u32;
            for op in dynamic {
                pool.extend_from_slice(&op);
            }
        }
        for word in words {
            be(&mut records, word);
        }
    }
    let mut out = vec![];
    for word in [5, 2, 14] {
        be(&mut out, word);
    }
    out.push(0);
    be(&mut out, program.rules.len() as u32);
    out.extend_from_slice(&records);
    for word in [5, 0, 8, 0, 2, 0, 0, 0, 0, pool.len() as u32] {
        be(&mut out, word);
    }
    out.extend_from_slice(&pool);
    Ok(out)
}
