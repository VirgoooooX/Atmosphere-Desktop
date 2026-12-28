//! Two-state visual freeze proxy, keyed by effective weather location and scene policy.
//! No ice-thickness/safety inference. Only chronological, complete UTC hourly history.
use crate::weather::{City, TemperatureHour};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const HOUR: i64 = 3600;
const MAX_HOURS: usize = 720;
const MAX_HISTORY: usize = MAX_HOURS + 25;
const EPSILON: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub freeze_hours: usize,
    pub freeze_mean_c: f32,
    pub thaw_hours: usize,
    pub thaw_mean_c: f32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            freeze_hours: 120,
            freeze_mean_c: -2.8,
            thaw_hours: 72,
            thaw_mean_c: 3.0,
        }
    }
}

impl Policy {
    pub fn valid(&self) -> bool {
        (1..=MAX_HOURS).contains(&self.freeze_hours)
            && (1..=MAX_HOURS).contains(&self.thaw_hours)
            && self.freeze_mean_c.is_finite()
            && (-100.0..0.0).contains(&self.freeze_mean_c)
            && self.thaw_mean_c.is_finite()
            && self.thaw_mean_c > 0.0
            && self.thaw_mean_c <= 70.0
    }
}

/// Label/radius/geocoder result names must not identify a weather history.
/// Coordinates and timezone do, as do the capability/thresholds and scene ID.
pub fn location_key(scene_id: &str, city: &City, policy: Policy) -> String {
    fn bits(x: f64) -> u64 {
        if x == 0.0 { 0 } else { x.to_bits() }
    }
    format!(
        "freeze-v1:{}:{}:{:016x}:{:016x}:{}:{}:{}:{:08x}:{}:{:08x}",
        scene_id.len(),
        scene_id,
        bits(city.latitude),
        bits(city.longitude),
        city.timezone.len(),
        city.timezone,
        policy.freeze_hours,
        policy.freeze_mean_c.to_bits(),
        policy.thaw_hours,
        policy.thaw_mean_c.to_bits(),
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub key: String,
    pub frozen: bool,
    /// Most recent completed UTC hour evaluated with sufficient real history.
    pub evaluated_hour: Option<i64>,
}

struct Window {
    length: usize,
    samples: VecDeque<f64>,
    sum: f64,
}
impl Window {
    fn new(length: usize) -> Self {
        Self {
            length,
            samples: VecDeque::with_capacity(length),
            sum: 0.0,
        }
    }
    fn push(&mut self, value: f32) {
        if self.samples.len() == self.length {
            self.sum -= self.samples.pop_front().unwrap();
        }
        self.samples.push_back(f64::from(value));
        self.sum += f64::from(value);
    }
    fn mean(&self) -> Option<f64> {
        (self.samples.len() == self.length).then(|| self.sum / self.length as f64)
    }
}

impl State {
    pub fn matches(&self, key: &str) -> bool {
        !key.is_empty() && self.key == key
    }

    /// Synchronise only a matching scene/location/policy. Returns current visual
    /// state. A new key starts liquid; same-key network failure or insufficient
    /// evidence holds the last known state. Strictly ignore future/current open
    /// hour, non-UTC-hour timestamps, duplicates, reordered or stale batches.
    ///
    /// Never bridge a gap or invalid temperature: use only the newest contiguous
    /// valid suffix ending at the most recently completed UTC hour. Reconstruct
    /// fresh state in chronological order from that suffix (bounded 31 days),
    /// or on restart use its earlier samples to warm the rolling windows without
    /// re-evaluating already processed hours. No extrapolation through outage or
    /// clock regression. The caller must reject stale network replies and persist
    /// this state atomically in the configuration alongside its effective key.
    pub fn update(
        &mut self,
        key: &str,
        policy: Policy,
        history: &[TemperatureHour],
        now: i64,
    ) -> bool {
        if !policy.valid() || key.is_empty() {
            *self = Self::default();
            return false;
        }
        if !self.matches(key) {
            *self = Self {
                key: key.to_owned(),
                ..Self::default()
            };
        }
        // Temperature at the hour boundary is instantaneous; exclude the open
        // current hour anyway to avoid accidental future model values.
        if now < HOUR * 2 {
            return self.frozen;
        }
        let eligible = now.div_euclid(HOUR) * HOUR - HOUR;
        if self.evaluated_hour.is_some_and(|t| t >= eligible) {
            return self.frozen;
        }
        // Cap work, retaining enough actual samples to evaluate either policy.
        let history = &history[history.len().saturating_sub(MAX_HISTORY)..];
        if history.iter().any(|h| h.at < 0 || h.at % HOUR != 0)
            || history.windows(2).any(|p| p[1].at <= p[0].at)
        {
            return self.frozen;
        }
        let end = history.partition_point(|h| h.at <= eligible);
        let history = &history[..end];
        fn valid(h: &TemperatureHour) -> bool {
            h.temp.is_finite() && (-100.0..=70.0).contains(&h.temp)
        }
        // No freshness = no transition, even if a stale cold archive passed the
        // threshold. A correct actual batch must reach the last completed hour.
        let Some(last) = history.last() else {
            return self.frozen;
        };
        if last.at != eligible || !valid(last) {
            return self.frozen;
        }
        let mut start = history.len() - 1;
        while start > 0
            && history[start].at - history[start - 1].at == HOUR
            && valid(&history[start - 1])
        {
            start -= 1;
        }

        let mut freeze = Window::new(policy.freeze_hours);
        let mut thaw = Window::new(policy.thaw_hours);
        for hour in &history[start..] {
            freeze.push(hour.temp);
            thaw.push(hour.temp);
            if self.evaluated_hour.is_some_and(|t| hour.at <= t) {
                continue;
            }
            if self.frozen {
                if let Some(m) = thaw.mean() {
                    if m >= f64::from(policy.thaw_mean_c) - EPSILON {
                        self.frozen = false;
                    }
                    self.evaluated_hour = Some(hour.at);
                }
            } else if let Some(m) = freeze.mean() {
                if m <= f64::from(policy.freeze_mean_c) + EPSILON {
                    self.frozen = true;
                }
                self.evaluated_hour = Some(hour.at);
            }
        }
        self.frozen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: i64 = 1_700_000_000 / HOUR * HOUR;
    fn at(i: usize) -> i64 {
        BASE + i as i64 * HOUR
    }
    fn data(values: &[f32], start: usize) -> Vec<TemperatureHour> {
        values
            .iter()
            .enumerate()
            .map(|(i, &temp)| TemperatureHour {
                at: at(start + i),
                temp,
            })
            .collect()
    }
    fn now_after(start: usize, count: usize) -> i64 {
        at(start + count) + 17
    }

    #[test]
    fn defaults_and_validation() {
        let p = Policy::default();
        assert_eq!(
            (p.freeze_hours, p.thaw_hours, p.freeze_mean_c, p.thaw_mean_c),
            (120, 72, -2.8, 3.0)
        );
        assert!(p.valid());
        assert!(
            !Policy {
                freeze_hours: 0,
                ..p
            }
            .valid()
        );
        assert!(
            !Policy {
                thaw_hours: 721,
                ..p
            }
            .valid()
        );
        assert!(
            !Policy {
                freeze_mean_c: f32::NAN,
                ..p
            }
            .valid()
        );
        assert!(
            !Policy {
                thaw_mean_c: -1.,
                ..p
            }
            .valid()
        );
    }
    #[test]
    fn thresholds_and_refreeze_after_replay() {
        let p = Policy::default();
        let mut s = State::default();
        let a = data(&vec![-2.8; 119], 0);
        assert!(!s.update("A", p, &a, now_after(0, 119)));
        let mut a = data(&vec![-2.8; 120], 0);
        assert!(s.update("A", p, &a, now_after(0, 120)));
        a.extend(data(&vec![3.; 71], 120));
        assert!(s.update("A", p, &a, now_after(0, 191)));
        a.extend(data(&[3.], 191));
        assert!(!s.update("A", p, &a, now_after(0, 192)));
        a.extend(data(&vec![-2.8; 120], 192));
        assert!(s.update("A", p, &a, now_after(0, 312)));
        // Fresh install reconstructs each event, including the latest transition.
        assert!(State::default().update("A", p, &a, now_after(0, 312)));
    }
    #[test]
    fn only_rolling_mean_not_continuous_negative() {
        let p = Policy::default();
        let mut s = State::default();
        let mut a = vec![-4.; 120];
        a[0] = 5.;
        a[37] = 7.;
        assert!(s.update("A", p, &data(&a, 0), now_after(0, 120)));
        let mut t = State::default();
        a.fill(-2.7);
        assert!(!t.update("A", p, &data(&a, 0), now_after(0, 120)));
    }
    #[test]
    fn gaps_and_invalid_values_never_bridge() {
        let p = Policy::default();
        let mut a = data(&vec![-20.; 121], 0);
        a.remove(40);
        let mut s = State::default();
        assert!(!s.update("A", p, &a, now_after(0, 121)));
        let mut a = data(&vec![-20.; 121], 0);
        a[40].temp = f32::NAN;
        assert!(!s.update("A", p, &a, now_after(0, 121)));
        a[40].temp = -20.;
        assert!(s.update("A", p, &a, now_after(0, 121)));
        assert!(s.update("A", p, &[], now_after(0, 400)));
        let mut warm = data(&vec![20.; 80], 400);
        warm[20].temp = f32::NAN;
        assert!(s.update("A", p, &warm, now_after(400, 80)));
        let warm = data(&vec![5.; 72], 600);
        assert!(!s.update("A", p, &warm, now_after(600, 72)));
    }
    #[test]
    fn duplicates_order_future_and_stale_rejected() {
        let p = Policy::default();
        let mut a = data(&vec![-10.; 120], 0);
        let mut s = State::default();
        assert!(!s.update("A", p, &a, now_after(0, 121))); // stale last hour
        let mut dup = data(&vec![-10.; 121], 0);
        dup[60].at = dup[59].at;
        assert!(!s.update("A", p, &dup, now_after(0, 121)));
        let mut reorder = data(&vec![-10.; 121], 0);
        reorder.swap(39, 40);
        assert!(!s.update("A", p, &reorder, now_after(0, 121)));
        // Only 119 closed samples, even when forecast extends into future.
        a.extend(data(&vec![-10.; 24], 120));
        assert!(!s.update("A", p, &a, now_after(0, 119)));
        assert!(s.update("A", p, &a, now_after(0, 120)));
        let last = s.evaluated_hour;
        assert!(s.update("A", p, &data(&vec![20.; 100], 0), now_after(0, 100)));
        assert_eq!(s.evaluated_hour, last);
        assert!(s.update("A", p, &[], now_after(0, 720)));
    }
    #[test]
    fn location_policy_restart_identity() {
        let p = Policy::default();
        let c = City {
            name: "label A".into(),
            latitude: 39.920791836,
            longitude: 116.386322379,
            timezone: "Asia/Shanghai".into(),
        };
        let a = location_key("scene", &c, p);
        let mut c2 = c.clone();
        c2.name = "other label".into();
        assert_eq!(a, location_key("scene", &c2, p));
        c2.latitude += 0.001;
        assert_ne!(a, location_key("scene", &c2, p));
        assert_ne!(a, location_key("scene2", &c, p));
        let mut s = State::default();
        assert!(s.update(&a, p, &data(&vec![-5.; 150], 0), now_after(0, 150)));
        let json = serde_json::to_string(&s).unwrap();
        let mut loaded: State = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, s);
        assert!(loaded.update(&a, p, &[], now_after(0, 400)));
        let newp = Policy {
            freeze_hours: 121,
            ..p
        };
        let key2 = location_key("scene", &c, newp);
        assert_ne!(a, key2);
        assert!(!loaded.update(&key2, newp, &[], now_after(0, 400)));
        assert!(!loaded.update(&a, p, &[], now_after(0, 401)));
    }
    #[test]
    fn documented_beijing_proxy_fixture() {
        // Daily ERA5-Land means from the actual 2023-11-24..28 partial freeze
        // and 2025-12-28..2026-01-05 subsequently complete freeze. Each daily
        // mean is repeated as an hourly synthetic fixture; NOT raw hourly data.
        let p = Policy::default();
        let expand = |d: &[f32]| {
            d.iter()
                .flat_map(|&v| std::iter::repeat_n(v, 24))
                .collect::<Vec<_>>()
        };
        let partial = expand(&[-4.4, -4.1, -2.6, 0.1, -1.9]);
        let mut s = State::default();
        assert!(!s.update("A", p, &data(&partial, 0), now_after(0, partial.len())));
        let full = expand(&[-1.9, -1.3, -2.7, -5.4, -4.2, -4., -2., -0.8, -2.9]);
        assert!(s.update("B", p, &data(&full, 0), now_after(0, full.len())));
    }
}
