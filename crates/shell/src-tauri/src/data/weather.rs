//! Live weather for the landmark scenes, from Open-Meteo (data under CC BY 4.0\). A request carries only a
//! landmark's own coordinates, goes out through the workspace's own route, and is made at most every 30
//! minutes a place, and only while that scene shows.

use std::future::Future;
use std::time::{Duration, SystemTime};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::State;
use wis_core::{WisError, WisResult, WorkspaceId};

use crate::state::AppState;

/// The landmark scenes that follow the weather, at their places; mirrors their `time.place` in the shell's
/// catalogue.
pub const WEATHER_PLACES: &[(&str, f64, f64)] = &[
    ("marina-bay", 1.2895, 103.8707),
    ("golden-gate", 37.8297, -122.4836),
    ("yosemite", 37.7156, -119.6774),
    ("fuji", 35.5011, 138.8013),
];
const ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";
const FIELDS: &str = "cloud_cover,cloud_cover_low,visibility,rain,showers,snowfall,weather_code";
const FRESH: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);
const WAIT: Duration = Duration::from_secs(20);
const MAX_BODY: usize = 64 * 1024;

/// Each 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SceneWeather {
    pub cloud: f32,
    pub fog: f32,
    pub rain: f32,
    pub snow: f32,
    pub storm: f32,
}

/// When a place was last asked about, and what came back. Wall-clock time.
type Reading = (SystemTime, Option<SceneWeather>);

/// One for each of [`WEATHER_PLACES`].
static READINGS: [tokio::sync::Mutex<Option<Reading>>; WEATHER_PLACES.len()] =
    [const { tokio::sync::Mutex::const_new(None) }; WEATHER_PLACES.len()];

/// Why there is no reading: the workspace's own route failed, or the service did.
#[derive(Debug)]
enum Miss {
    Route(String),
    Service(String),
}

fn url(lat: f64, lon: f64) -> String {
    format!("{ENDPOINT}?latitude={lat}&longitude={lon}&current={FIELDS}")
}

/// Whether a reading taken at `at` still stands at `now`: a failed one for less long, and `None` once the clock has
/// gone back.
fn fresh(at: SystemTime, now: SystemTime, read: bool) -> bool {
    now.duration_since(at)
        .is_ok_and(|age| age < if read { FRESH } else { RETRY })
}

/// The weather an Open-Meteo `current` reply describes, or `None` if it holds no cloud cover. Rain and snow come as
/// amounts over the reply's interval.
fn weather_from(body: &[u8]) -> Option<SceneWeather> {
    #[derive(Deserialize)]
    struct Reply {
        current: Current,
    }
    #[derive(Deserialize)]
    struct Current {
        interval: Option<f64>,
        cloud_cover: Option<f64>,
        cloud_cover_low: Option<f64>,
        visibility: Option<f64>,
        rain: Option<f64>,
        showers: Option<f64>,
        snowfall: Option<f64>,
        weather_code: Option<u16>,
    }

    let now = serde_json::from_slice::<Reply>(body).ok()?.current;
    let code = now.weather_code.unwrap_or(0);
    let unit = |v: f64| v.clamp(0.0, 1.0) as f32;
    let hourly = 3600.0 / now.interval.filter(|s| *s > 0.0).unwrap_or(3600.0);
    // WMO codes: fog 45 and 48, rain 51 to 67 and 80 to 82, snow 71 to 77 and 85 to 86, thunder 95 to 99.
    let (fogged, raining, snowing) = (
        matches!(code, 45 | 48),
        matches!(code, 51..=67 | 80..=82 | 95..=99),
        matches!(code, 71..=77 | 85 | 86),
    );
    let seen = now
        .visibility
        .map_or(0.0, |metres| (5000.0 - metres) / 4000.0);
    let low = now
        .cloud_cover_low
        .map_or(0.0, |percent| (percent / 100.0 - 0.6) / 0.4)
        * 0.7;
    let fog = seen.max(low);
    let rain = ((now.rain.unwrap_or(0.0) + now.showers.unwrap_or(0.0)) * hourly / 4.0)
        .max(0.0)
        .sqrt();
    let snow = (now.snowfall.unwrap_or(0.0) * hourly / 1.5).max(0.0).sqrt();

    Some(SceneWeather {
        cloud: unit(now.cloud_cover? / 100.0),
        fog: unit(if fogged { fog.max(0.85) } else { fog }),
        rain: unit(if raining { rain.max(0.25) } else { rain }),
        snow: unit(if snowing { snow.max(0.25) } else { snow }),
        storm: if matches!(code, 95..=99) { 1.0 } else { 0.0 },
    })
}

async fn fetch(
    state: &AppState,
    workspace: WorkspaceId,
    lat: f64,
    lon: f64,
) -> Result<Option<SceneWeather>, Miss> {
    let port = state
        .ensure_proxy_for(workspace)
        .await
        .map_err(|err| Miss::Route(format!("proxy unavailable: {err:?}")))?;
    let client = reqwest::Proxy::all(format!("http://127.0.0.1:{port}"))
        .and_then(|proxy| {
            reqwest::Client::builder()
                .proxy(proxy)
                .redirect(reqwest::redirect::Policy::none())
                .build()
        })
        .map_err(|err| Miss::Route(format!("client: {err}")))?;
    let service = |err: reqwest::Error| Miss::Service(err.to_string());
    let reply = client
        .get(url(lat, lon))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(service)?;
    let mut body = Vec::new();
    let mut chunks = reply.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.map_err(service)?);
        if body.len() > MAX_BODY {
            return Err(Miss::Service("reply is too large".into()));
        }
    }

    Ok(weather_from(&body))
}

/// The place's reading, asking `fetch` only when there is none fresh. The slot is held while asking.
async fn reading<F, Fut>(
    slot: &tokio::sync::Mutex<Option<Reading>>,
    now: impl Fn() -> SystemTime,
    fetch: F,
) -> Option<SceneWeather>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Option<SceneWeather>, Miss>>,
{
    let mut kept = slot.lock().await;
    if let Some((at, weather)) = *kept {
        if fresh(at, now(), weather.is_some()) {
            return weather;
        }
    }
    match fetch().await {
        Ok(weather) => {
            *kept = Some((now(), weather));
            weather
        }
        Err(Miss::Service(err)) => {
            log::warn!("weather: {err}");
            *kept = Some((now(), None));
            None
        }
        Err(Miss::Route(err)) => {
            log::warn!("weather: {err}");
            None
        }
    }
}

/// The weather now at a landmark scene's place, or `None` when it cannot be had. Readings are shared by every
/// workspace and window, so a place goes to the network at most every 30 minutes.
#[tauri::command]
pub async fn scene_weather(
    state: State<'_, AppState>,
    workspace: WorkspaceId,
    scene: String,
) -> WisResult<Option<SceneWeather>> {
    let index = WEATHER_PLACES
        .iter()
        .position(|(id, ..)| *id == scene)
        .ok_or_else(|| WisError::InvalidInput {
            message: "that scene has no weather".into(),
        })?;
    let (_, lat, lon) = WEATHER_PLACES[index];
    let ask = || async {
        tokio::time::timeout(WAIT, fetch(&state, workspace, lat, lon))
            .await
            .unwrap_or_else(|_| Err(Miss::Route("timed out".into())))
    };

    Ok(reading(&READINGS[index], SystemTime::now, ask).await)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use super::*;

    fn reply(current: &str) -> Vec<u8> {
        format!(
            r#"{{"latitude":37.82,"longitude":-122.48,"current":{{"time":"2026-11-26T12:00","interval":900,{current}}}}}"#
        )
        .into_bytes()
    }

    fn read(current: &str) -> SceneWeather {
        weather_from(&reply(current)).expect("a reading")
    }

    #[test]
    fn a_clear_day_is_clear() {
        let clear = read(
            r#""cloud_cover":0,"cloud_cover_low":0,"visibility":24140.0,"rain":0.0,"showers":0.0,"snowfall":0.0,"weather_code":0"#,
        );
        assert_eq!(
            clear,
            SceneWeather {
                cloud: 0.0,
                fog: 0.0,
                rain: 0.0,
                snow: 0.0,
                storm: 0.0
            }
        );
    }

    #[test]
    fn cloud_cover_is_a_fraction_and_fog_follows_visibility_low_cloud_or_its_code() {
        let hazy = read(r#""cloud_cover":75,"visibility":3000.0,"weather_code":3"#);
        assert_eq!((hazy.cloud, hazy.fog), (0.75, 0.5));
        assert_eq!(
            read(r#""cloud_cover":100,"visibility":9000.0,"weather_code":45"#).fog,
            0.85
        );
        assert_eq!(
            read(r#""cloud_cover":100,"visibility":9000.0,"weather_code":48"#).fog,
            0.85
        );
        assert_eq!(read(r#""cloud_cover":10,"visibility":200.0"#).fog, 1.0);
        assert_eq!(
            read(r#""cloud_cover":100,"cloud_cover_low":100,"visibility":20000.0"#).fog,
            0.7
        );
        assert_eq!(
            read(r#""cloud_cover":100,"cloud_cover_low":80,"visibility":20000.0"#).fog,
            0.35
        );
        assert_eq!(
            read(r#""cloud_cover":100,"cloud_cover_low":50,"visibility":20000.0"#).fog,
            0.0
        );
    }

    #[test]
    fn rain_and_snow_are_rates_an_hour_drizzle_shows_and_codes_give_a_floor() {
        // A quarter of a millimetre an hour, given for a quarter of an hour.
        assert_eq!(
            read(r#""cloud_cover":90,"rain":0.0625,"showers":0.0,"weather_code":51"#).rain,
            0.25
        );
        assert_eq!(
            read(r#""cloud_cover":100,"rain":3.0,"showers":5.0,"weather_code":65"#).rain,
            1.0
        );
        assert_eq!(
            read(r#""cloud_cover":100,"rain":0.0,"weather_code":61"#).rain,
            0.25
        );
        let snow = read(r#""cloud_cover":100,"snowfall":0.09375,"weather_code":73"#);
        assert_eq!((snow.snow, snow.rain), (0.5, 0.0));
        assert_eq!(
            read(r#""cloud_cover":100,"snowfall":0.0,"weather_code":77"#).snow,
            0.25
        );
        let hourly = String::from_utf8(reply(r#""cloud_cover":90,"rain":1.0"#))
            .unwrap()
            .replace(r#""interval":900"#, r#""interval":3600"#);
        assert_eq!(weather_from(hourly.as_bytes()).unwrap().rain, 0.5);
        let untimed = hourly.replace(r#""interval":3600,"#, "");
        assert_eq!(weather_from(untimed.as_bytes()).unwrap().rain, 0.5);
    }

    #[test]
    fn thunder_is_a_storm_with_rain() {
        let storm = read(r#""cloud_cover":100,"rain":0.25,"weather_code":95"#);
        assert_eq!((storm.storm, storm.rain), (1.0, 0.5));
        assert_eq!(read(r#""cloud_cover":100,"weather_code":99"#).storm, 1.0);
        assert_eq!(read(r#""cloud_cover":100,"weather_code":82"#).storm, 0.0);
    }

    #[test]
    fn a_reply_without_cloud_cover_or_that_is_not_json_says_nothing() {
        assert_eq!(weather_from(&reply(r#""visibility":100.0"#)), None);
        assert_eq!(weather_from(&reply(r#""cloud_cover":null"#)), None);
        assert_eq!(weather_from(b"<html>rate limited</html>"), None);
        assert_eq!(
            weather_from(br#"{"error":true,"reason":"Latitude must be in range"}"#),
            None
        );
    }

    #[test]
    fn a_reading_stands_half_an_hour_a_failure_five_minutes_and_neither_once_the_clock_goes_back() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let after = |secs| at + Duration::from_secs(secs);
        assert!(fresh(at, after(29 * 60), true));
        assert!(!fresh(at, after(30 * 60), true));
        assert!(fresh(at, after(4 * 60), false));
        assert!(!fresh(at, after(5 * 60), false));
        assert!(!fresh(after(5), at, true));
    }

    #[test]
    fn a_request_names_only_the_landmark_s_place_and_what_is_wanted() {
        let (_, lat, lon) = WEATHER_PLACES[1];
        assert_eq!(
            url(lat, lon),
            "https://api.open-meteo.com/v1/forecast?latitude=37.8297&longitude=-122.4836\
             &current=cloud_cover,cloud_cover_low,visibility,rain,showers,snowfall,weather_code"
        );
    }

    const SUNNY: SceneWeather = SceneWeather {
        cloud: 0.0,
        fog: 0.0,
        rain: 0.0,
        snow: 0.0,
        storm: 0.0,
    };

    /// A clock that reads whatever second the test sets.
    fn clock(secs: &AtomicU64) -> impl Fn() -> SystemTime + '_ {
        move || SystemTime::UNIX_EPOCH + Duration::from_secs(secs.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn a_place_is_asked_again_only_once_its_reading_is_old() {
        let (slot, secs, asked) = (
            tokio::sync::Mutex::new(None),
            AtomicU64::new(1000),
            AtomicUsize::new(0),
        );
        let ask = || async {
            asked.fetch_add(1, Ordering::SeqCst);
            Ok(Some(SUNNY))
        };
        assert_eq!(reading(&slot, clock(&secs), ask).await, Some(SUNNY));
        secs.store(1000 + 29 * 60, Ordering::SeqCst);
        assert_eq!(reading(&slot, clock(&secs), ask).await, Some(SUNNY));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        secs.store(1000 + 31 * 60, Ordering::SeqCst);
        reading(&slot, clock(&secs), ask).await;
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_service_failure_is_kept_five_minutes_but_a_route_failure_is_not() {
        let (slot, secs, asked) = (
            tokio::sync::Mutex::new(None),
            AtomicU64::new(1000),
            AtomicUsize::new(0),
        );
        let down = || async {
            asked.fetch_add(1, Ordering::SeqCst);
            Err(Miss::Service("offline".into()))
        };
        assert_eq!(reading(&slot, clock(&secs), down).await, None);
        secs.store(1000 + 4 * 60, Ordering::SeqCst);
        assert_eq!(reading(&slot, clock(&secs), down).await, None);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        secs.store(1000 + 6 * 60, Ordering::SeqCst);
        reading(&slot, clock(&secs), down).await;
        assert_eq!(asked.load(Ordering::SeqCst), 2);

        let (slot, refused) = (tokio::sync::Mutex::new(None), AtomicUsize::new(0));
        let route = || async {
            refused.fetch_add(1, Ordering::SeqCst);
            Err(Miss::Route("no proxy".into()))
        };
        reading(&slot, clock(&secs), route).await;
        reading(&slot, clock(&secs), route).await;
        assert_eq!(refused.load(Ordering::SeqCst), 2);
        assert!(slot.lock().await.is_none());
    }
}
