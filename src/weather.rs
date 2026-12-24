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
#[derive(Clone, Serialize, Deserialize)]
pub struct Forecast {
    pub city: City,
    pub at: i64,
    pub offset: i32,
    pub kind: u8,
    pub depth: f32,
    pub temp: f32,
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
        51..=57 | 61 | 80 => 5,
        63 | 81 => 6,
        65 | 82 => 7,
        95..=99 => 8,
        71 | 77 => 9,
        73 | 85 => 10,
        75 | 86 => 11,
        66 | 67 => 13,
        _ => 2,
    }
}
fn fetch(city: Option<City>, query: String) -> Option<Reply> {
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
        .query("hourly", "snowfall,temperature_2m")
        .query("current", "weather_code,temperature_2m")
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    let mut depth = 0f32;
    let hourly = &data["hourly"];
    for (f, t) in hourly["snowfall"]
        .as_array()?
        .iter()
        .zip(hourly["temperature_2m"].as_array()?)
        .take(72)
    {
        depth =
            (depth + f.as_f64()? as f32 / 8. - (t.as_f64()? as f32).max(0.) * 0.003).clamp(0., 1.);
    }
    Some(Reply::Weather(Forecast {
        city,
        at: chrono::Utc::now().timestamp(),
        offset: data["utc_offset_seconds"].as_i64()? as i32,
        kind: code(data["current"]["weather_code"].as_i64()?),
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
