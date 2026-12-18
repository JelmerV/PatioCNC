//! Output and display length units shared across the neutral program IR and verification readers.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Units {
    Metric,
    Imperial,
}

impl Units {
    pub fn factor(self) -> f64 {
        if self == Units::Imperial {
            25.4
        } else {
            1.0
        }
    }

    pub fn name(self) -> &'static str {
        if self == Units::Imperial {
            "in"
        } else {
            "mm"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_and_imperial_factors_and_names() {
        assert_eq!((Units::Metric.factor(), Units::Metric.name()), (1.0, "mm"));
        assert_eq!(
            (Units::Imperial.factor(), Units::Imperial.name()),
            (25.4, "in")
        );
    }
}
