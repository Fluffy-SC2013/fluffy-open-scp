//! Compatibility error surface for source conditional diagnostics.
#[derive(Debug, PartialEq, Eq)]
pub enum ConditionError {
    UnsupportedExpression(usize),
    Expected { offset: usize, token: &'static str },
    WorkLimit,
    Evaluation(crate::numbers::NumericError),
}
