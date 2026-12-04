//! Destination boundaries: GB/GetInitialDestinations{,__2}.c and GetNextDestinations.c.
//! This describes raw plans, not an executed transaction or specialized rule.
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Destination {
    pub index: usize,
    pub id: u32,
    pub life: [f32; 2],
    pub phase_boundary: bool,
    pub action: &'static str,
}
pub fn destination_plan(ops: &[(u32, f32, f32)]) -> Vec<Destination> {
    ops.iter()
        .enumerate()
        .map(|(index, &(id, lo, hi))| {
            // The first destination is always part of the initial search set.
            // Later nonnegative lower-life values delimit fallback phases.
            let phase_boundary = index > 0 && lo >= 0.0;
            let action = if phase_boundary {
                match id {
                    0 => "destroy_transaction",
                    1 => "revert_transaction",
                    2 => "restart_destinations",
                    _ => "sink_candidate",
                }
            } else {
                "sink_candidate"
            };
            Destination {
                index,
                id,
                life: [lo, hi],
                phase_boundary,
                action,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timed_revert_is_not_a_missing_sink() {
        let p = destination_plan(&[(0xE596B834, -1.0, -1.0), (1, 15.0, 15.0)]);
        assert_eq!(p[0].action, "sink_candidate");
        assert_eq!(p[1].action, "revert_transaction");
        assert!(p[1].phase_boundary);
    }
    #[test]
    fn controlnet_timed_destroy_and_restart() {
        assert_eq!(
            destination_plan(&[(0x26A2E32F, -1.0, -1.0), (0, 10.0, 10.0)])[1].action,
            "destroy_transaction"
        );
        assert_eq!(
            destination_plan(&[(99, -1.0, -1.0), (2, 3.0, 5.0)])[1].action,
            "restart_destinations"
        );
    }
    #[test]
    fn small_id_inside_search_set_is_not_assumed_control() {
        assert_eq!(
            destination_plan(&[(1, -1.0, -1.0)])[0].action,
            "sink_candidate"
        );
        assert_eq!(
            destination_plan(&[(99, -1.0, -1.0), (1, -1.0, -1.0)])[1].action,
            "sink_candidate"
        );
    }
}
