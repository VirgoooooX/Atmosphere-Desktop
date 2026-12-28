use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{sync::mpsc::*, time::Duration};
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct City {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: String,
}
impl City {
    /// Names are display labels; identity is the exact normalized coordinates
    /// and timezone (consistent with freeze-state keys, including signed zero).
    fn bits(v: f64) -> u64 {
        if v == 0.0 { 0 } else { v.to_bits() }
    }
    pub fn key(&self) -> String {
        format!(
            "site-v1:{:016x}:{:016x}:{}:{}",
            Self::bits(self.latitude),
            Self::bits(self.longitude),
            self.timezone.len(),
            self.timezone
        )
    }
    pub fn same_site(&self, other: &Self) -> bool {
        Self::bits(self.latitude) == Self::bits(other.latitude)
            && Self::bits(self.longitude) == Self::bits(other.longitude)
            && self.timezone == other.timezone
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct TemperatureHour {
    /// Unix time (UTC seconds) at the beginning of this provider sample.
    pub at: i64,
    pub temp: f32,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Forecast {
    pub city: City,
    pub at: i64,
    pub offset: i32,
    pub kind: u8,
    pub depth: f32,
    #[serde(default)]
    pub residue: f32,
    #[serde(default)]
    pub rainbow: f32,
    pub temp: f32,
    #[serde(default)]
    pub air: Option<[f32; 4]>,
    #[serde(default)]
    pub daylight: Option<[f32; 2]>,
    /// Only populated for an ice-capable active location. A failed optional
    /// history request must not discard the otherwise valid weather reply.
    #[serde(default)]
    pub history: Vec<TemperatureHour>,
    #[serde(default)]
    pub history_attempted: bool,
}
impl Forecast {
    /// The settings snapshot only paints current weather. Don't allocate/copy
    /// up to 720 hourly samples each UI repaint.
    pub fn display_snapshot(&self) -> Self {
        Self {
            city: self.city.clone(),
            at: self.at,
            offset: self.offset,
            kind: self.kind,
            depth: self.depth,
            residue: self.residue,
            rainbow: self.rainbow,
            temp: self.temp,
            air: self.air,
            daylight: self.daylight,
            history: Vec::new(),
            history_attempted: self.history_attempted,
        }
    }
}
pub enum Reply {
    Cities(Vec<City>),
    Weather(Forecast),
    Failed,
}
pub struct Network {
    pub pending: Option<Receiver<Reply>>,
    pub next: i64,
    pub status: String,
}
impl Network {
    pub fn new() -> Self {
        Self {
            pending: None,
            next: 0,
            status: String::new(),
        }
    }
    pub fn request(&mut self, city: Option<City>, query: String) {
        let (tx, rx) = channel();
        self.pending = Some(rx);
        self.status = "正在连接 Open-Meteo…".into();
        std::thread::spawn(move || {
            let _ = tx.send(fetch(city, query).unwrap_or(Reply::Failed));
        });
    }
    pub fn request_weather(&mut self, city: City, include_history: bool) {
        let (tx, rx) = channel();
        self.pending = Some(rx);
        self.status = "正在连接 Open-Meteo…".into();
        std::thread::spawn(move || {
            let _ = tx.send(
                fetch_with_history(Some(city), String::new(), include_history)
                    .unwrap_or(Reply::Failed),
            );
        });
    }
    pub fn poll(&mut self) -> Option<Reply> {
        let out = match self.pending.as_ref()?.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return None,
            _ => Reply::Failed,
        };
        self.pending = None;
        self.status.clear();
        Some(out)
    }
}
fn code(v: i64) -> u8 {
    match v {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 3,
        45 | 48 => 4,
        56 | 57 | 66 | 67 => 13,
        51 | 53 | 61 | 80 => 5,
        55 | 63 | 81 => 6,
        65 | 82 => 7,
        95..=99 => 8,
        71 | 77 | 85 => 9,
        73 => 10,
        75 => 11,
        86 => 12,
        _ => 2,
    }
}
fn classify(wmo: i64, rain: f32, snow: f32) -> u8 {
    if rain > 0.1 && snow > 0.1 {
        13
    } else {
        code(wmo)
    }
}
// Web simulate72hMeteorology. The wallpaper only needs terrain and glass,
// but residual snow on surfaces also suppresses post-rain beads.
fn deposits(hourly: &Value, kind: u8, rime: bool) -> (f32, f32, f32) {
    let mut ground = 0f32;
    let mut load = 0f32;
    let (mut frost, mut dew) = (0f32, 0f32);
    let (mut hours, mut mm) = (99, 0f32);
    let count = hourly["time"].as_array().map_or(0, Vec::len);
    for i in count.saturating_sub(72)..count {
        let field = |key: &str, default: f32| hourly[key][i].as_f64().map_or(default, |x| x as f32);
        let tc = field("temperature_2m", 3.);
        let rain = field("rain", 0.);
        let snow = field("snowfall", 0.);
        let code = field("weather_code", 0.) as i64;
        let k = classify(code, rain, snow);
        let day = field("is_day", 1.) == 1.;
        let wind = field("wind_speed_10m", 8.);
        let skin = field("surface_temperature", f32::NAN);
        let point = field("dew_point_2m", f32::NAN);
        if rain > 0. || snow > 0. || k >= 5 {
            frost = 0.;
            dew = 0.;
        } else if code == 48 {
            frost = 1.;
            dew = 0.;
        } else if skin.is_finite() && point.is_finite() {
            let gain = if field("relative_humidity_2m", 85.) >= 75. && skin <= point + 0.6 {
                (0.32 - wind * 0.018).max(0.)
            } else {
                0.
            };
            let dry = if gain > 0. {
                0.
            } else {
                (if day { 0.24 } else { 0.06 }) + wind * 0.008
            };
            if skin <= 0. {
                frost = (frost + dew + gain - dry * 0.45).clamp(0., 1.);
                dew = 0.;
            } else {
                let melt = frost.min(0.12 + skin * 0.12);
                frost -= melt;
                dew = ((dew + gain - dry).max(0.) + melt).min(1.);
            }
        } else {
            frost = 0.;
            dew = 0.;
        }
        hours += 1;
        let (melt, ratio) = match k {
            13 => ((0.10 + rain * 0.10).min(0.30) + tc.max(0.) * 0.012, 0.78),
            9..=12 => {
                if tc <= 2.5 && (snow > 0. || k >= 10) {
                    hours = 99;
                    mm = 0.;
                    ground = (ground
                        + if snow > 0. {
                            (snow * 0.32).min(0.34)
                        } else if k >= 11 {
                            0.30
                        } else {
                            0.16
                        })
                    .min(1.);
                    if k >= 10 || snow >= 0.35 {
                        load = (load + if snow > 1.2 || k >= 11 { 0.34 } else { 0.17 }).min(1.);
                    }
                }
                (
                    if tc > 3. {
                        0.06
                    } else if tc > 2.5 {
                        0.02
                    } else {
                        0.
                    },
                    0.75,
                )
            }
            _ if k >= 5 || rain >= 0.15 => {
                hours = 0;
                mm = if rain > 0. {
                    rain
                } else if k >= 7 {
                    2.5
                } else if k == 6 {
                    0.8
                } else {
                    0.2
                };
                ((0.07 + rain * 0.11).min(0.38) + tc.max(0.) * 0.014, 0.78)
            }
            0 if !day => (
                if tc > 2.5 {
                    0.008 + (tc - 2.5) * 0.004
                } else {
                    0.
                },
                0.82,
            ),
            0 => (
                if tc <= 0. {
                    0.012
                } else if tc <= 2. {
                    0.028
                } else {
                    0.042 + (tc - 2.) * 0.012
                },
                0.82,
            ),
            _ => (
                if tc <= 1. {
                    0.004
                } else if tc <= 5. {
                    0.016
                } else {
                    0.045 + (tc - 5.) * 0.01
                },
                0.82,
            ),
        };
        ground = (ground - melt * ratio).max(0.);
        load = (load - melt).max(0.);
    }
    if load <= 0.02 && ground <= 0.02 && kind < 5 {
        ground = ground.max(if rime { 0.25 } else { frost * 0.15 });
    }
    let residue = if kind < 5 && hours <= 2 && load < 0.08 {
        (1. - hours as f32 / 2.6) * (0.35 + mm * 0.20).min(1.)
    } else {
        0.
    };
    let rainbow = if kind == 0 && residue > 0. && hours <= 1 && mm >= 0.6 {
        (0.35 + 0.55 * ((mm - 0.4) / 2.6).min(1.)) * if hours == 0 { 1. } else { 0.72 }
    } else {
        0.
    };
    (ground, residue, rainbow)
}
fn fetch(city: Option<City>, query: String) -> Option<Reply> {
    fetch_with_history(city, query, false)
}

/// Accept only actual provider-returned, completed hourly samples. Missing values remain
/// missing (gaps are visible to freeze hysteresis); duplicate/out-of-order data
/// invalidates this history instead of sorting away provider errors.
fn temperature_history(data: &Value, now: i64) -> Vec<TemperatureHour> {
    if data["utc_offset_seconds"].as_i64() != Some(0) {
        return vec![];
    }
    let Some(times) = data["hourly"]["time"].as_array() else {
        return vec![];
    };
    let Some(temps) = data["hourly"]["temperature_2m"].as_array() else {
        return vec![];
    };
    if times.len() != temps.len() || times.len() > 24 * 366 {
        return vec![];
    }
    let mut last = None;
    let mut out = Vec::new();
    for (t, temp) in times.iter().zip(temps) {
        let Some(at) = t.as_i64() else { return vec![] };
        if at.rem_euclid(3600) != 0 || last.is_some_and(|prev| at <= prev) {
            return vec![];
        }
        last = Some(at);
        // The API may send a forecast for the current or next hour; require
        // the whole preceding hour to have elapsed before using it.
        if at.saturating_add(3600) <= now {
            if let Some(temp) = temp.as_f64().filter(|v| (-100.0..=65.0).contains(v)) {
                out.push(TemperatureHour {
                    at,
                    temp: temp as f32,
                });
            }
        }
    }
    out
}

fn fetch_with_history(city: Option<City>, query: String, include_history: bool) -> Option<Reply> {
    use ureq::tls::{TlsConfig, TlsProvider};
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .new_agent();
    let Some(city) = city else {
        let data: Value = agent
            .get("https://geocoding-api.open-meteo.com/v1/search")
            .query("name", &query)
            .query("language", "zh")
            .query("count", "6")
            .call()
            .ok()?
            .body_mut()
            .read_json()
            .ok()?;
        let mut cities = vec![];
        if let Some(rows) = data["results"].as_array() {
            for row in rows {
                if let Ok(mut c) = serde_json::from_value::<City>(row.clone()) {
                    c.name = format!(
                        "{} · {} {}",
                        c.name,
                        row["admin1"].as_str().unwrap_or(""),
                        row["country"].as_str().unwrap_or("")
                    );
                    cities.push(c)
                }
            }
        }
        return Some(Reply::Cities(cities));
    };
    let data: Value = agent
        .get("https://api.open-meteo.com/v1/forecast")
        .query("latitude", city.latitude.to_string())
        .query("longitude", city.longitude.to_string())
        .query("timezone", &city.timezone)
        .query("past_hours", "72")
        .query("forecast_hours", "1")
        .query("hourly", "snowfall,temperature_2m,rain,weather_code,is_day,surface_temperature,dew_point_2m,relative_humidity_2m,wind_speed_10m")
        .query("daily","sunrise,sunset")
        .query("current", "weather_code,temperature_2m,relative_humidity_2m,wind_speed_10m,cloud_cover,visibility,rain,snowfall,is_day")
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    let cur = &data["current"];
    let number = |key: &str| cur[key].as_f64().map(|v| v as f32);
    let event = |key: &str| -> Option<f32> {
        let day = cur["time"].as_str()?.get(..10)?;
        let time = data["daily"][key]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .find(|v| v.starts_with(day))?;
        Some(time.get(11..13)?.parse::<f32>().ok()? * 60. + time.get(14..16)?.parse::<f32>().ok()?)
    };
    let wmo = cur["weather_code"].as_i64()?;
    let kind = classify(wmo, number("rain")?, number("snowfall")?);
    let (depth, residue, mut rainbow) = deposits(&data["hourly"], kind, wmo == 48);
    let daylight = event("sunrise").zip(event("sunset")).map(|(a, b)| [a, b]);
    let cloud = number("cloud_cover")?;
    if number("is_day")? != 1. || cloud > 70. {
        rainbow = 0.;
    } else {
        let elev = if let Some([rise, set]) = daylight.filter(|[a, b]| b > a) {
            let time = cur["time"].as_str()?;
            let progress = (time.get(11..13)?.parse::<f32>().ok()? * 60.
                + time.get(14..16)?.parse::<f32>().ok()?
                - rise)
                / (set - rise);
            let x = ((progress - 0.5).abs() * 2. / 0.75).min(1.);
            if progress <= 0.02 || progress >= 0.98 {
                0.
            } else {
                0.35 + 0.65 * x * x * (3. - 2. * x)
            }
        } else {
            0.7
        };
        rainbow *= elev * (1. - ((cloud - 45.) / 35.).max(0.));
    }
    let at = chrono::Utc::now().timestamp();
    let history = if include_history {
        // Keep the original ISO-local weather/sunrise parser untouched.
        // Request UTC epochs independently for DST-safe physical freeze state.
        let temperature: Option<Value> = (|| {
            agent
                .get("https://api.open-meteo.com/v1/forecast")
                .query("latitude", city.latitude.to_string())
                .query("longitude", city.longitude.to_string())
                .query("timezone", "GMT")
                .query("timeformat", "unixtime")
                .query("past_hours", "720")
                .query("forecast_hours", "1")
                .query("hourly", "temperature_2m")
                .call()
                .ok()?
                .body_mut()
                .read_json()
                .ok()
        })();
        temperature
            .as_ref()
            .map_or_else(Vec::new, |data| temperature_history(data, at))
    } else {
        Vec::new()
    };
    Some(Reply::Weather(Forecast {
        daylight,
        residue,
        rainbow,
        air: Some([
            number("relative_humidity_2m")?,
            number("wind_speed_10m")?,
            number("cloud_cover")?,
            number("visibility")?,
        ]),
        city,
        at,
        history,
        history_attempted: include_history,
        offset: data["utc_offset_seconds"].as_i64()? as i32,
        kind,
        depth,
        temp: data["current"]["temperature_2m"].as_f64()? as f32,
    }))
}
#[test]
fn codes() {
    assert_eq!(code(95), 8);
    assert_eq!(code(73), 10);
    assert_eq!(code(67), 13);
}

#[test]
#[ignore = "requires Open-Meteo"]
fn live() {
    let Some(Reply::Cities(cities)) = fetch(None, "Wuxi".into()) else {
        panic!("geocoding")
    };
    let Some(Reply::Weather(f)) = fetch(Some(cities[0].clone()), String::new()) else {
        panic!("forecast")
    };
    assert!((0.0..=1.0).contains(&f.depth));
}

#[test]
fn rain_then_snow() {
    let mut hourly = serde_json::json!({"time":[0,1],"rain":[1.,0.],"weather_code":[63,0],"temperature_2m":[2.,0.],"snowfall":[0.,0.]});
    let (_, residue, bow) = deposits(&hourly, 0, false);
    assert!(residue > 0. && bow > 0.);
    hourly["weather_code"][1] = 73.into();
    hourly["snowfall"][1] = 1.into();
    assert_eq!(deposits(&hourly, 10, false), (0.32, 0., 0.));
    assert_eq!(classify(63, 0.3, 0.2), 13);
}

#[cfg(test)]
mod location_history_tests {
    use super::*;

    #[test]
    fn utc_temperature_history_keeps_gaps_and_excludes_unfinished_hours() {
        let mut data = serde_json::json!({
            "utc_offset_seconds": 0,
            "hourly": {"time":[0,3600,7200,10800,14400], "temperature_2m":[-3.2,null,2.5,-1.0,3.0]}
        });
        assert_eq!(
            temperature_history(&data, 12600),
            vec![
                TemperatureHour { at: 0, temp: -3.2 },
                TemperatureHour {
                    at: 7200,
                    temp: 2.5
                },
            ]
        );
        data["utc_offset_seconds"] = 28800.into();
        assert!(temperature_history(&data, 20000).is_empty());
        data["utc_offset_seconds"] = 0.into();
        data["hourly"]["time"][2] = 3600.into();
        assert!(temperature_history(&data, 20000).is_empty());
        data["hourly"]["time"][2] = 7200.into();
        data["hourly"]["temperature_2m"][0] = 100.into();
        assert_eq!(
            temperature_history(&data, 12600),
            vec![TemperatureHour {
                at: 7200,
                temp: 2.5
            }]
        );
        data["hourly"]["time"] = serde_json::json!([0, 3600]);
        assert!(temperature_history(&data, 20000).is_empty());
    }

    #[test]
    fn exact_site_identity_ignores_display_label_only() {
        let a = City {
            name: "a".into(),
            latitude: 39.9207918361198,
            longitude: 116.38632237911224,
            timezone: "Asia/Shanghai".into(),
        };
        let mut b = a.clone();
        b.name = "different display".into();
        assert_eq!(a.key(), b.key());
        assert!(a.same_site(&b));
        b.latitude = f64::from_bits(b.latitude.to_bits() + 1);
        assert_ne!(a.key(), b.key());
        assert!(!a.same_site(&b));
        let mut c = a.clone();
        c.latitude = -0.0;
        b = c.clone();
        b.latitude = 0.0;
        assert_eq!(b.key(), c.key());
        assert!(b.same_site(&c));
        b.timezone = "UTC".into();
        assert!(!b.same_site(&c));
    }

    #[test]
    fn display_forecast_has_no_history_allocation() {
        let f: Forecast = serde_json::from_value(serde_json::json!({
            "city":{"name":"a","latitude":1.0,"longitude":2.0,"timezone":"UTC"},
            "at":10,"offset":0,"kind":1,"depth":0.0,"temp":1.5,
            "history":[{"at":0,"temp":1.0}],"history_attempted":true
        }))
        .unwrap();
        let snap = f.display_snapshot();
        assert!(snap.history.is_empty());
        assert_eq!(f.history.len(), 1);
        assert_eq!(snap.temp, f.temp);
        assert!(snap.history_attempted);
    }
}
