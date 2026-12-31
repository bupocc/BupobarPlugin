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
        lookup(city, |term| {
            let raw = get(&format!(
                "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=zh&format=json",
                percent_encode(term)
            ))?;
            serde_json::from_str::<Value>(&raw).map_err(|e| e.to_string())
        })
    };
    if req["search"] == true {
        println!("{}", search()?);
        return Ok(());
    }
    let (latitude, longitude) = match (req["lat"].as_f64(), req["lon"].as_f64()) {
        (Some(lat), Some(lon)) => (lat, lon),
        _ => {
            let v = search()?;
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

fn pinyin_query(city: &str) -> Option<String> {
    use pinyin::ToPinyin;
    if !city.chars().any(|ch| ch.to_pinyin().is_some()) {
        return None;
    }
    let trimmed = city.trim_end_matches(['市', '县', '区']);
    let trimmed = if trimmed.chars().count() >= 2 {
        trimmed
    } else {
        city
    };
    let mut result = String::new();
    let mut rest = trimmed;
    for (prefix, roman) in [
        ("重庆", "chongqing"),
        ("长沙", "changsha"),
        ("长春", "changchun"),
        ("长安", "changan"),
        ("厦门", "xiamen"),
        ("乐山", "leshan"),
        ("六安", "luan"),
        ("朝阳", "chaoyang"),
    ] {
        if let Some(suffix) = trimmed.strip_prefix(prefix) {
            result.push_str(roman);
            rest = suffix;
            break;
        }
    }
    for ch in rest.chars() {
        if let Some(p) = ch.to_pinyin() {
            result.push_str(p.plain());
        } else {
            result.push(ch);
        }
    }
    Some(result)
}
fn lookup(city: &str, fetch: impl Fn(&str) -> Result<Value, String>) -> Result<Value, String> {
    let first = fetch(city);
    let Some(other) = pinyin_query(city) else {
        return first;
    };
    let second = fetch(&other);
    let (mut base, additional) = match (first, second) {
        (Ok(a), Ok(b)) => (a, b),
        (Ok(v), _) | (_, Ok(v)) => return Ok(v),
        (Err(e), _) => return Err(e),
    };
    let mut rows = base["results"].as_array().cloned().unwrap_or_default();
    for item in additional["results"].as_array().into_iter().flatten() {
        if !rows.iter().any(|v| {
            (!item["id"].is_null() && v["id"] == item["id"])
                || (v["latitude"] == item["latitude"] && v["longitude"] == item["longitude"])
        }) {
            rows.push(item.clone());
        }
    }
    base["results"] = Value::Array(rows);
    Ok(base)
}
#[test]
fn combined_lookup() {
    assert_eq!(pinyin_query("重庆市").as_deref(), Some("chongqing"));
    assert_eq!(pinyin_query("London"), None);
    let result = lookup("钦州市", |q| {
        Ok(match q {
            "钦州市" => serde_json::json!({"results":[{"id":1,"latitude":2}]}),
            "qinzhou" => {
                serde_json::json!({"results":[{"id":1,"latitude":2},{"id":2,"latitude":3}]})
            }
            _ => panic!(),
        })
    })
    .unwrap();
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
}
