//! Open-Meteo (CC BY 4.0). Only explicit location queries are sent.
mod http;
use http::get;
use serde_json::Value;
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
fn main() -> Result<(), String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let req: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    let city = req["city"].as_str().ok_or("缺少城市")?.trim();
    if city.is_empty() || city.chars().count() > 128 {
        return Err("无效地区".into());
    }
    let search = || {
        get(&format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=zh&format=json",
            percent_encode(city)
        ))
    };
    if req["search"] == true {
        println!("{}", search()?);
        return Ok(());
    }
    let (latitude, longitude) = match (req["lat"].as_f64(), req["lon"].as_f64()) {
        (Some(lat), Some(lon)) => (lat, lon),
        _ => {
            let v: Value = serde_json::from_str(&search()?).map_err(|e| e.to_string())?;
            let v = &v["results"][0];
            (
                v["latitude"].as_f64().ok_or("未找到地区")?,
                v["longitude"].as_f64().ok_or("未找到地区")?,
            )
        }
    };
    if latitude.abs() > 90. || longitude.abs() > 180. {
        return Err("无效坐标".into());
    }
    let forecast_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude:.4}&longitude={longitude:.4}\
&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,\
wind_direction_10m,weather_code\
&hourly=temperature_2m,weather_code\
&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7"
    );
    println!("{}", get(&forecast_url)?);
    Ok(())
}
#[test]
fn encodes_chinese() {
    assert_eq!(percent_encode("北京"), "%E5%8C%97%E4%BA%AC");
}
