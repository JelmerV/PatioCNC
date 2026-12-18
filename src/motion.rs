//! Re-export of neutral motion physics from `patio-verify`, plus the `Machine` adapters that read
//! axis speed and acceleration limits from project machine settings.
use crate::model::Machine;

pub use patio_verify::motion::{cap_speed, retime, retime_until, Motion, Rates, DEFAULT_JUNCTION};

impl Machine {
    /// The top speed of each axis (`rate`, `rate_y`, `rate_z`; Y and Z follow X where not set), infinite where there is none.
    pub fn rates(&self) -> Rates {
        let ok = |a: Option<f64>| a.filter(|a| a.is_finite() && *a > 0.0);
        let x = ok(self.rate);
        [
            x.unwrap_or(f64::INFINITY),
            ok(self.rate_y).or(x).unwrap_or(f64::INFINITY),
            ok(self.rate_z).or(x).unwrap_or(f64::INFINITY),
        ]
    }

    /// The motion limits, when the machine has an acceleration set.
    pub fn motion(&self) -> Option<Motion> {
        let ok = |a: Option<f64>| {
            a.filter(|a| a.is_finite() && *a > 0.0)
                .map(|a| a.clamp(1.0, 100_000.0))
        };
        let x = ok(self.accel)?;
        Some(Motion {
            accel: [
                x,
                ok(self.accel_y).unwrap_or(x),
                ok(self.accel_z).unwrap_or(x),
            ],
            junction: self
                .junction
                .filter(|j| j.is_finite() && *j > 0.0)
                .unwrap_or(DEFAULT_JUNCTION)
                .clamp(0.0001, 10.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_gives_y_and_z_the_x_value_unless_they_are_set() {
        let mut mc = Machine::default();
        mc.accel = Some(200.0);
        assert_eq!(mc.motion().unwrap().accel, [200.0; 3]);
        mc.accel_z = Some(50.0);
        assert_eq!(mc.motion().unwrap().accel, [200.0, 200.0, 50.0]);
        mc.accel_y = Some(0.0); // nonsense is ignored
        assert_eq!(mc.motion().unwrap().accel, [200.0, 200.0, 50.0]);
    }

    #[test]
    fn y_and_z_follow_x_unless_they_are_set() {
        let mut m = Machine::default();
        assert!(m.rates().iter().all(|r| r.is_infinite()));
        m.rate = Some(3000.0);
        assert_eq!(m.rates(), [3000.0; 3]);
        m.rate_z = Some(600.0);
        assert_eq!(m.rates(), [3000.0, 3000.0, 600.0]);
        m.rate = None;
        assert_eq!(m.rates()[0], f64::INFINITY);
        assert_eq!(m.rates()[2], 600.0);
    }
}
