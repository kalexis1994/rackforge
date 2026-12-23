//! Numeric switches follow the instrument's readback, including edits made with a fader.
use super::{ActionColor, ParameterKind};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ValueStep {
    value: f64,
    color: Option<ActionColor>,
}

pub(super) fn valid_steps(steps: &[ValueStep]) -> bool {
    (2..=32).contains(&steps.len())
        && steps.iter().all(|step| step.value.is_finite())
        && steps.windows(2).all(|pair| pair[0].value < pair[1].value)
}

/// Float parameters may round to their declared step. Integer targets must
/// belong to the parameter's exact grid, including negative transpositions.
fn tolerance(kind: &ParameterKind, value: f64) -> Option<f64> {
    match *kind {
        ParameterKind::Float {
            minimum,
            maximum,
            step,
            ..
        } if (minimum..=maximum).contains(&value) => Some(step * 0.5),
        ParameterKind::Integer {
            minimum,
            maximum,
            step,
            ..
        } if value.fract() == 0.
            && value.abs() <= 9_007_199_254_740_991.
            && (minimum..=maximum).contains(&(value as i64))
            && step > 0
            && (value as i64).abs_diff(minimum) % step as u64 == 0 =>
        {
            Some(0.)
        }
        _ => None,
    }
}

pub(super) fn target(
    kind: &ParameterKind,
    current: f64,
    target: f64,
    off: Option<f64>,
    color: ActionColor,
) -> Option<(bool, f64, ActionColor)> {
    let epsilon = tolerance(kind, target)?;
    if let Some(off) = off {
        tolerance(kind, off)?;
        if (off - target).abs() <= epsilon {
            return None;
        }
        let active = (current - off).abs() > epsilon;
        return Some((active, if active { off } else { target }, color));
    }
    Some(((current - target).abs() <= epsilon, target, color))
}

pub(super) fn cycle(
    kind: &ParameterKind,
    current: f64,
    steps: &[ValueStep],
    color: ActionColor,
) -> Option<(bool, f64, ActionColor)> {
    let default = match *kind {
        ParameterKind::Float { default, .. } => default,
        ParameterKind::Integer { default, .. } => default as f64,
        _ => return None,
    };
    let epsilon = tolerance(kind, current)?;
    if steps
        .iter()
        .any(|step| tolerance(kind, step.value).is_none())
        || steps
            .windows(2)
            .any(|pair| pair[1].value - pair[0].value <= epsilon * 2.)
    {
        return None;
    }
    // A value between stops advances to the next higher stop, then wraps.
    let next = steps
        .iter()
        .find(|step| step.value > current + epsilon)
        .unwrap_or(steps.first()?);
    let hue = steps
        .iter()
        .find(|step| (step.value - current).abs() <= epsilon)
        .and_then(|step| step.color)
        .unwrap_or(color);
    Some(((current - default).abs() > epsilon, next.value, hue))
}
