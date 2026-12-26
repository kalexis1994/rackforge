//! Six-operator FM topology. Algorithm numbers are one-based, node indices zero-based.
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub algorithm: String,
    pub feedback: String,
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub modulators: [u8; 6],
    pub feedback: [usize; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub algorithm: usize,
    pub feedback: usize,
    pub route: Route,
}

impl Spec {
    pub fn valid(&self) -> bool {
        self.algorithm != self.feedback
            && [&self.algorithm, &self.feedback].iter().all(|id| {
                !id.trim().is_empty() && id.len() <= 96 && !id.chars().any(char::is_control)
            })
            && (1..=32).contains(&self.routes.len())
            && self.routes.iter().all(|route| {
                route.feedback.iter().all(|&i| i < 6)
                    && route
                        .modulators
                        .iter()
                        .enumerate()
                        .all(|(i, &mask)| mask < 64 && mask & ((2 << i) - 1) == 0)
            })
    }

    pub fn read(&self, value: impl Fn(&str) -> Option<f64>) -> Option<State> {
        let number = value(&self.algorithm)?;
        let depth = value(&self.feedback)?;
        if number.fract() != 0.0 || depth.fract() != 0.0 || !(0.0..=7.0).contains(&depth) {
            return None;
        }
        let algorithm = number as usize;
        Some(State {
            algorithm,
            feedback: depth as usize,
            route: *self.routes.get(algorithm.checked_sub(1)?)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_ambiguous_routes_and_missing_or_invalid_telemetry() {
        let mut spec = Spec {
            algorithm: "algorithm".into(),
            feedback: "feedback".into(),
            routes: vec![Route {
                modulators: [2, 4, 0, 16, 32, 0],
                feedback: [3, 5],
            }],
        };
        assert!(spec.valid());
        assert!(spec.read(|_| None).is_none());
        assert!(spec.read(|_| Some(0.)).is_none());
        assert!(spec.read(|_| Some(1.5)).is_none());
        assert!(spec.read(|_| Some(2.)).is_none());
        assert_eq!(spec.read(|_| Some(1.)).unwrap().route.feedback, [3, 5]);
        spec.routes[0].modulators[1] = 2;
        assert!(!spec.valid());
        spec.routes[0].modulators[1] = 4;
        spec.routes[0].feedback[0] = 6;
        assert!(!spec.valid());
    }
}
