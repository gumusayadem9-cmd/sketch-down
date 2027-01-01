//! Where the sun is, after NOAA's solar calculator (Meeus, "Astronomical Algorithms").
//! Good to about a hundredth of a degree in this century; refraction is left out.

use glam::DVec3;

/// Angles in degrees. North is +Y, east is +X; azimuth runs clockwise from north.
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    pub azimuth: f64,
    pub altitude: f64,
}

impl Sun {
    /// `hour` is local clock time, `utc` its offset, both in hours.
    pub fn at(date: (i32, u32, u32), hour: f64, utc: f64, lat: f64, lon: f64) -> Self {
        let sin = |deg: f64| deg.to_radians().sin();
        let cos = |deg: f64| deg.to_radians().cos();
        let t = (julian_day(date) + (hour - utc) / 24.0 - 2_451_545.0) / 36525.0;
        let mean_lon = 280.46646 + t * (36000.76983 + t * 0.0003032);
        let anomaly = 357.52911 + t * (35999.05029 - t * 0.0001537);
        let ecc = 0.016708634 - t * (0.000042037 + t * 0.0000001267);
        let centre = sin(anomaly) * (1.914602 - t * (0.004817 + t * 0.000014))
            + sin(2.0 * anomaly) * (0.019993 - t * 0.000101)
            + sin(3.0 * anomaly) * 0.000289;
        let node = 125.04 - 1934.136 * t;
        let lon_apparent = mean_lon + centre - 0.00569 - 0.00478 * sin(node);
        let tilt = 23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0
            + 0.00256 * cos(node);
        let decl = (sin(tilt) * sin(lon_apparent)).asin().to_degrees();
        // Equation of time, in minutes.
        let y = (tilt.to_radians() * 0.5).tan().powi(2);
        let eot = 4.0
            * (y * sin(2.0 * mean_lon) - 2.0 * ecc * sin(anomaly)
                + 4.0 * ecc * y * sin(anomaly) * cos(2.0 * mean_lon)
                - 0.5 * y * y * sin(4.0 * mean_lon)
                - 1.25 * ecc * ecc * sin(2.0 * anomaly))
            .to_degrees();
        let solar_minutes = hour * 60.0 + eot + 4.0 * lon - 60.0 * utc;
        let angle = solar_minutes / 4.0 - 180.0;
        let (east, north, up) = (
            -cos(decl) * sin(angle),
            sin(decl) * cos(lat) - cos(decl) * sin(lat) * cos(angle),
            sin(lat) * sin(decl) + cos(lat) * cos(decl) * cos(angle),
        );
        Self {
            azimuth: east.atan2(north).to_degrees().rem_euclid(360.0),
            altitude: up.clamp(-1.0, 1.0).asin().to_degrees(),
        }
    }
    /// Unit vector toward the sun, with the model's +Y turned `north` degrees clockwise from true north.
    pub fn direction(&self, north: f64) -> DVec3 {
        let (sa, ca) = (self.azimuth - north).to_radians().sin_cos();
        let (se, ce) = self.altitude.to_radians().sin_cos();
        DVec3::new(sa * ce, ca * ce, se)
    }
}

/// At 0 h UTC.
fn julian_day((y, m, d): (i32, u32, u32)) -> f64 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let century = y.div_euclid(100);
    let leap = 2 - century + century.div_euclid(4);
    (365.25 * (y + 4716) as f64).floor() + (30.6001 * (m + 1) as f64).floor() + d as f64 + leap as f64 - 1524.5
}

const MONTHS: [u16; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// Day of an ordinary year, from 1, as (month, day).
pub fn month_day(day: u16) -> (u32, u32) {
    let mut left = day.clamp(1, 365);
    for (i, n) in MONTHS.into_iter().enumerate() {
        if left <= n {
            return (i as u32 + 1, left as u32);
        }
        left -= n;
    }
    (12, 31)
}
pub fn day_of_year(month: u32, day: u32) -> u16 {
    let m = month.clamp(1, 12) as usize - 1;
    MONTHS[..m].iter().sum::<u16>() + (day.max(1) as u16).min(MONTHS[m])
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANKARA: (f64, f64) = (39.93, 32.86);

    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} != {b}");
    }

    #[test]
    fn julian_days() {
        assert_eq!(julian_day((2000, 1, 1)), 2_451_544.5);
        assert_eq!(julian_day((1987, 1, 27)), 2_446_822.5);
        assert_eq!(julian_day((1988, 6, 19)), 2_447_331.5);
    }

    /// The worked example in NREL's Solar Position Algorithm report: zenith 50.11162°, azimuth 194.34024°,
    /// of which about 0.014° is refraction at 820 mbar.
    #[test]
    fn agrees_with_nrel_example() {
        let s = Sun::at((2003, 10, 17), 12.0 + 30.5 / 60.0, -7.0, 39.742476, -105.1786);
        near(s.altitude, 90.0 - 50.11162, 0.03);
        near(s.azimuth, 194.34024, 0.02);
    }

    /// Highest point of the day, found by sampling.
    fn noon(date: (i32, u32, u32), lat: f64, lon: f64, utc: f64) -> (f64, Sun) {
        (0..1440)
            .map(|m| m as f64 / 60.0)
            .map(|h| (h, Sun::at(date, h, utc, lat, lon)))
            .max_by(|a, b| a.1.altitude.total_cmp(&b.1.altitude))
            .unwrap()
    }

    #[test]
    fn solstices_in_ankara() {
        let (h, s) = noon((2025, 6, 21), ANKARA.0, ANKARA.1, 3.0);
        near(s.altitude, 90.0 - ANKARA.0 + 23.44, 0.02);
        near(s.azimuth, 180.0, 1.0);
        // Clock noon is late there: 45° E is the meridian of UTC+3.
        near(h, 12.0 + (45.0 - ANKARA.1) / 15.0 + 1.9 / 60.0, 0.05);
        let (_, s) = noon((2025, 12, 21), ANKARA.0, ANKARA.1, 3.0);
        near(s.altitude, 90.0 - ANKARA.0 - 23.44, 0.02);
    }

    #[test]
    fn equinox_day_is_half_light_and_rises_in_the_east() {
        let up = (0..1440).filter(|m| Sun::at((2025, 3, 20), *m as f64 / 60.0, 3.0, ANKARA.0, ANKARA.1).altitude > 0.0);
        near(up.count() as f64, 720.0, 4.0);
        let morning = Sun::at((2025, 3, 20), 6.95, 3.0, ANKARA.0, ANKARA.1);
        near(morning.altitude, 0.0, 1.0);
        near(morning.azimuth, 90.0, 1.0);
        assert!(morning.direction(0.0).x > 0.99);
    }

    #[test]
    fn southern_and_polar_places() {
        // Sydney's noon sun stands in the north.
        let (_, s) = noon((2025, 12, 21), -33.87, 151.21, 10.0);
        near(s.altitude, 90.0 - 33.87 + 23.44, 0.02);
        assert!(s.azimuth < 10.0 || s.azimuth > 350.0);
        // Midnight sun.
        assert!(Sun::at((2025, 6, 21), 0.0, 1.0, 78.0, 15.0).altitude > 10.0);
        assert!(Sun::at((2025, 12, 21), 12.0, 1.0, 78.0, 15.0).altitude < -10.0);
    }

    #[test]
    fn north_angle_turns_the_sun() {
        let s = Sun { azimuth: 90.0, altitude: 0.0 };
        assert!(s.direction(0.0).distance(DVec3::X) < 1e-12);
        assert!(s.direction(90.0).distance(DVec3::Y) < 1e-12);
    }

    #[test]
    fn days_round_trip() {
        for d in 1..=365 {
            let (m, day) = month_day(d);
            assert_eq!(day_of_year(m, day), d);
        }
        assert_eq!(month_day(60), (3, 1));
        assert_eq!(month_day(172), (6, 21));
        assert_eq!(day_of_year(2, 31), 59);
    }
}
