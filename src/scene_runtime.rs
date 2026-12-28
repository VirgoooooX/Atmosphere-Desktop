//! Scene-specific weather identity and two-state ice choice. No graphics work here.
//! The renderer only replaces complete texture/depth sets; this decides targets.
use crate::{
    freeze, gpu,
    model::{Config, Scene},
    weather::{City, Network, Reply},
};
use chrono::{Datelike, TimeZone, Utc};
use std::collections::{BTreeMap, BTreeSet};

pub fn desired_frozen(scene: &Scene, cfg: &Config, meta: &gpu::SceneMeta, stamp: i64) -> bool {
    let Some(policy) = meta.freeze_policy else {
        return false;
    };
    if scene.mode == 2 {
        return scene.frozen_water && scene.season == 4;
    }
    // A synthetic four-season cycle or random preset must never inherit today's ice.
    if scene.mode != 0 || (scene.season != 0 && scene.season != 4) {
        return false;
    }
    let Some(city) = cfg.effective_city(meta.location.as_ref()) else {
        return false;
    };
    // Same authored winter substrate as Simulation (Nov 12 – Apr 04), not a new
    // meteorological threshold. An explicit nonwinter date/season stays liquid.
    // Frozen winter overrides mixed season weights until the true state thaws.
    if scene.season == 0 {
        let offset = cfg.utc_offset_for(Some(city));
        let Some(dt) = Utc
            .timestamp_opt(stamp.saturating_add(i64::from(offset)), 0)
            .single()
        else {
            return false;
        };
        let d = scene.date.unwrap_or(dt.date_naive());
        let md = d.month() * 100 + d.day();
        if (405..1112).contains(&md) {
            return false;
        }
    }
    let key = freeze::location_key(&meta.scene_id, city, policy);
    cfg.freeze_states
        .get(&key)
        .is_some_and(|state| state.matches(&key) && state.frozen)
}

// Old packages remain on the exact fast path (no location-key construction
// or per-frame metadata allocation for an unsupported capability).
pub fn desired_layers(scene: &Scene, cfg: &Config, layers: &gpu::Layers, stamp: i64) -> bool {
    layers.supports_frozen && desired_frozen(scene, cfg, &layers.meta(), stamp)
}

#[derive(Clone)]
pub struct SiteNeed {
    city: City,
    /// Automatic real weather refresh, only while the actual desktop/preview uses it.
    active: bool,
    /// Real signed UTC temperature history for a declared capability.
    history: bool,
}
pub type Sites = BTreeMap<String, SiteNeed>;

pub fn add_site(
    sites: &mut Sites,
    cfg: &Config,
    scene: &Scene,
    meta: &gpu::SceneMeta,
    visible: bool,
) {
    let Some(city) = cfg.effective_city(meta.location.as_ref()) else {
        return;
    };
    let history = scene.mode == 0 && meta.freeze_policy.is_some();
    let active = visible && scene.mode == 0 && (scene.kind == 0 || history);
    let key = city.key();
    sites
        .entry(key)
        .and_modify(|s| {
            s.active |= active;
            s.history |= history;
        })
        .or_insert_with(|| SiteNeed {
            city: city.clone(),
            active,
            history,
        });
}

/// Refresh a matching state from a genuinely fresh history. Missing/gapped data
/// preserves a known state but never fabricates a new frozen surface.
pub fn evaluate_freeze(cfg: &mut Config, scene: &Scene, meta: &gpu::SceneMeta, stamp: i64) -> bool {
    let Some(policy) = meta.freeze_policy.filter(|_| scene.mode == 0) else {
        return false;
    };
    let Some(city) = cfg.effective_city(meta.location.as_ref()) else {
        return false;
    };
    let key = freeze::location_key(&meta.scene_id, city, policy);
    let Some(forecast) = cfg.forecast_for(city) else {
        return false;
    };
    if forecast.history.is_empty() {
        return false;
    }
    let eligible = stamp.div_euclid(3600) * 3600 - 3600;
    if cfg
        .freeze_states
        .get(&key)
        .is_some_and(|s| s.matches(&key) && s.evaluated_hour.is_some_and(|t| t >= eligible))
    {
        return false;
    }
    let history = forecast.history.clone();
    let old = cfg.freeze_states.get(&key).cloned().unwrap_or_default();
    let mut state = old.clone();
    state.update(&key, policy, &history, stamp);
    if state == old || state.evaluated_hour.is_none() {
        return false;
    }
    cfg.freeze_states.insert(key.clone(), state);
    // Persist a bounded map, keeping genuine known previous locations for restart
    // and returning to a city. The currently evaluated site may never be evicted.
    while cfg.freeze_states.len() > 32 {
        let Some(stale) = cfg
            .freeze_states
            .iter()
            .filter(|(k, _)| *k != &key)
            .min_by_key(|(_, s)| s.evaluated_hour)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        cfg.freeze_states.remove(&stale);
    }
    true
}

#[derive(Default)]
struct Timing {
    not_before: i64,
    failed: bool,
    history_requested: bool,
}

/// Single bounded weather request in flight, independent of city search.
/// Only still-relevant site replies can enter the cache. Old responses never
/// overwrite the currently selected city or attach its history to a new site.
pub struct WeatherQueue {
    network: Network,
    pending: Option<(City, bool)>,
    timing: BTreeMap<String, Timing>,
    forced: BTreeSet<String>,
}
impl WeatherQueue {
    pub fn new() -> Self {
        Self {
            network: Network::new(),
            pending: None,
            timing: BTreeMap::new(),
            forced: BTreeSet::new(),
        }
    }
    pub fn step(
        &mut self,
        cfg: &mut Config,
        sites: &Sites,
        refresh: Option<City>,
        stamp: i64,
    ) -> bool {
        let mut changed = false;
        self.timing.retain(|k, _| sites.contains_key(k));
        self.forced.retain(|k| sites.contains_key(k));
        if let Some(city) = refresh {
            let key = city.key();
            if sites.contains_key(&key) {
                self.forced.insert(key.clone());
                self.timing.remove(&key);
            }
        }
        if let Some(reply) = self.network.poll() {
            if let Some((expected, history)) = self.pending.take() {
                let key = expected.key();
                if let Some(need) = sites.get(&key).filter(|n| n.city.same_site(&expected)) {
                    let timing = self.timing.entry(key.clone()).or_default();
                    timing.history_requested = history;
                    match reply {
                        Reply::Weather(f) if f.city.same_site(&expected) => {
                            // A regular older mode's weather reply is still valid for
                            // this exact site, but must promptly be supplemented if
                            // a new ice-capable scene now requires UTC history.
                            let missing = history && f.history.is_empty();
                            changed |= cfg.accept_forecast(&expected, f);
                            timing.failed = missing;
                            timing.not_before = stamp
                                + if missing {
                                    300
                                } else if need.history && !history {
                                    0
                                } else {
                                    1800
                                };
                        }
                        _ => {
                            timing.failed = true;
                            timing.not_before = stamp + 300;
                        }
                    }
                }
            }
        }
        if self.pending.is_none() {
            // Explicit refresh gets priority over ordinary periodic updates.
            let next = sites
                .iter()
                .filter(|(key, need)| {
                    if self.forced.contains(*key) {
                        return true;
                    }
                    if !need.active {
                        return false;
                    }
                    if self.timing.get(*key).is_some_and(|t| {
                        t.not_before > stamp && (!need.history || t.history_requested)
                    }) {
                        return false;
                    }
                    let cached = cfg.cached_for(&need.city);
                    match cached {
                        Some(f) if f.at <= stamp && stamp - f.at < 1800 => {
                            need.history && (!f.history_attempted || f.history.is_empty())
                        }
                        _ => true,
                    }
                })
                .min_by_key(|(key, need)| {
                    (
                        !self.forced.contains(*key),
                        cfg.cached_for(&need.city).map_or(i64::MIN, |f| f.at),
                    )
                });
            if let Some((key, need)) = next {
                self.forced.remove(key);
                self.network
                    .request_weather(need.city.clone(), need.history);
                self.pending = Some((need.city.clone(), need.history));
                // The network has its own timeout; this prevents a same-loop
                // duplicate request even when a cached result is stale.
                let timing = self.timing.entry(key.clone()).or_default();
                timing.not_before = stamp + 30;
                timing.history_requested = need.history;
            }
        }
        changed
    }
    pub fn status(&self, city: Option<&City>) -> String {
        let Some(city) = city else {
            return String::new();
        };
        if self
            .pending
            .as_ref()
            .is_some_and(|(c, _)| c.same_site(city))
        {
            return "正在连接 Open-Meteo…".into();
        }
        if self.forced.contains(&city.key()) {
            return "等待刷新预报…".into();
        }
        if self.timing.get(&city.key()).is_some_and(|t| t.failed) {
            return "网络或历史数据暂不可用 · 保持已有状态".into();
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};
    fn city(name: &str, lat: f64) -> City {
        City {
            name: name.into(),
            latitude: lat,
            longitude: 116.3863224,
            timezone: "Asia/Shanghai".into(),
        }
    }
    fn meta(city: City) -> gpu::SceneMeta {
        gpu::SceneMeta {
            scene_id: "test-palace".into(),
            location: Some(city),
            freeze_policy: Some(freeze::Policy::default()),
            ..Default::default()
        }
    }
    fn at(month: u32) -> i64 {
        Utc.with_ymd_and_hms(2026, month, 15, 12, 0, 0)
            .single()
            .unwrap()
            .timestamp()
    }
    #[test]
    fn ice_selection_mode_location_and_season() {
        let beijing = city("故宫", 39.9207918);
        let wuxi = city("无锡", 31.57);
        let m = meta(beijing.clone());
        let mut cfg = Config::default();
        let mut sc = Scene::default();
        let key = freeze::location_key(&m.scene_id, &beijing, m.freeze_policy.unwrap());
        cfg.freeze_states.insert(
            key.clone(),
            freeze::State {
                key,
                frozen: true,
                evaluated_hour: Some(at(1) - 3600),
            },
        );
        assert!(desired_frozen(&sc, &cfg, &m, at(1)));
        sc.kind = 8;
        assert!(desired_frozen(&sc, &cfg, &m, at(1))); // weather override is independent.
        assert!(!desired_frozen(&sc, &cfg, &m, at(7)));
        sc.season = 1;
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
        sc.season = 0;
        cfg.set_manual_city(wuxi);
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
        cfg.follow_scene_weather();
        assert!(desired_frozen(&sc, &cfg, &m, at(1)));
        sc.mode = 1;
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
        sc.mode = 3;
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
        sc.mode = 2;
        sc.season = 4;
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
        sc.frozen_water = true;
        assert!(desired_frozen(&sc, &cfg, &m, at(7)));
        assert!(!desired_frozen(
            &sc,
            &cfg,
            &gpu::SceneMeta::default(),
            at(1)
        ));
        sc.mode = 0;
        sc.season = 0;
        sc.date = NaiveDate::from_ymd_opt(2026, 7, 15);
        assert!(!desired_frozen(&sc, &cfg, &m, at(1)));
    }
    fn response(city: City, stamp: i64) -> crate::weather::Forecast {
        crate::weather::Forecast {
            city,
            at: stamp,
            offset: 8 * 3600,
            kind: 0,
            depth: 0.,
            residue: 0.,
            rainbow: 0.,
            temp: -4.,
            air: None,
            daylight: None,
            history: vec![],
            history_attempted: false,
        }
    }
    #[test]
    fn delayed_location_reply_never_replaces_current_weather() {
        let mut q = WeatherQueue::new();
        let mut cfg = Config::default();
        let b = city("故宫", 39.92);
        let w = city("无锡", 31.57);
        let m = meta(b.clone());
        let sc = Scene::default();
        let stamp = Utc::now().timestamp();
        // A request was issued for Beijing. User switched to Wuxi before it returned.
        cfg.set_manual_city(w.clone());
        let mut sites = Sites::new();
        add_site(&mut sites, &cfg, &sc, &m, false);
        let (tx, rx) = std::sync::mpsc::channel();
        q.pending = Some((b.clone(), true));
        q.network.pending = Some(rx);
        tx.send(Reply::Weather(response(b.clone(), stamp))).unwrap();
        assert!(!q.step(&mut cfg, &sites, None, stamp));
        assert!(cfg.cached_for(&b).is_none());
        assert!(cfg.cached_for(&w).is_none());
        assert!(
            cfg.effective_city(m.location.as_ref())
                .unwrap()
                .same_site(&w)
        );
        let (tx, rx) = std::sync::mpsc::channel();
        q.pending = Some((w.clone(), true));
        q.network.pending = Some(rx);
        tx.send(Reply::Weather(response(w.clone(), stamp))).unwrap();
        assert!(q.step(&mut cfg, &sites, None, stamp));
        assert!(cfg.cached_for(&w).is_some());
        assert!(cfg.cached_for(&b).is_none());
        cfg.follow_scene_weather();
        assert!(
            cfg.effective_city(m.location.as_ref())
                .unwrap()
                .same_site(&b)
        );
        assert!(cfg.forecast_for(&b).is_none());
    }
    #[test]
    #[ignore = "actual Open-Meteo network; isolated provider history verification"]
    fn live_beijing_history_through_runtime() {
        let mut cfg = Config::default();
        let mut q = WeatherQueue::new();
        let m = meta(city("北京市 · 东城区（故宫）", 39.9207918361198));
        let sc = Scene::default();
        let mut sites = Sites::new();
        add_site(&mut sites, &cfg, &sc, &m, true);
        let start = std::time::Instant::now();
        loop {
            let stamp = Utc::now().timestamp();
            q.step(&mut cfg, &sites, None, stamp);
            if let Some(f) = cfg.forecast_for(m.location.as_ref().unwrap()) {
                assert!(f.history_attempted);
                assert!(
                    f.history.len() >= 120,
                    "actual history insufficient: {}",
                    f.history.len()
                );
                let n = f.history.len();
                let newest = f.history.last().unwrap().at;
                assert!(newest <= stamp.div_euclid(3600) * 3600 - 3600);
                assert!(f.history.windows(2).all(|p| p[1].at - p[0].at == 3600));
                let _ = evaluate_freeze(&mut cfg, &sc, &m, stamp);
                let key = freeze::location_key(
                    &m.scene_id,
                    m.location.as_ref().unwrap(),
                    m.freeze_policy.unwrap(),
                );
                assert!(
                    cfg.freeze_states
                        .get(&key)
                        .is_some_and(|s| s.evaluated_hour.is_some())
                );
                println!(
                    "ACTUAL UTC HISTORY samples={n}, latest_closed_hour={newest}, frozen={}",
                    cfg.freeze_states[&key].frozen
                );
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(40),
                "provider timeout"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    #[test]
    fn sites_independent_and_history_only_when_capable() {
        let cfg = Config::default();
        let b = meta(city("北京", 39.92));
        let mut w = meta(city("无锡", 31.57));
        w.freeze_policy = None;
        let mut s = Sites::new();
        let sc = Scene::default();
        add_site(&mut s, &cfg, &sc, &b, true);
        add_site(&mut s, &cfg, &sc, &w, true);
        assert_eq!(s.len(), 2);
        assert!(s[&b.location.as_ref().unwrap().key()].history);
        assert!(!s[&w.location.as_ref().unwrap().key()].history);
        let mut cfg = cfg;
        cfg.set_manual_city(city("天津", 39.1));
        let mut s = Sites::new();
        add_site(&mut s, &cfg, &sc, &b, true);
        add_site(&mut s, &cfg, &sc, &w, true);
        assert_eq!(s.len(), 1);
        assert!(s.values().next().unwrap().history);
    }
}
