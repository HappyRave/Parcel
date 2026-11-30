use serde::{Deserialize, Serialize};
#[cfg(windows)]
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

/// Offline home pin for the Map tab ("you").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeLocation {
    pub label: String,
    /// ISO 3166-1 alpha-2 country code.
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

const PRESETS: &[(&str, &str, f64, f64)] = &[
    ("Brussels", "BE", 50.85, 4.35),
    ("Antwerp", "BE", 51.22, 4.40),
    ("Ghent", "BE", 51.05, 3.72),
    ("Amsterdam", "NL", 52.37, 4.90),
    ("Rotterdam", "NL", 51.92, 4.48),
    ("London", "GB", 51.51, -0.13),
    ("Manchester", "GB", 53.48, -2.24),
    ("Dublin", "IE", 53.35, -6.26),
    ("Paris", "FR", 48.86, 2.35),
    ("Lyon", "FR", 45.76, 4.84),
    ("Berlin", "DE", 52.52, 13.40),
    ("Frankfurt", "DE", 50.11, 8.68),
    ("Munich", "DE", 48.14, 11.58),
    ("Zurich", "CH", 47.37, 8.54),
    ("Vienna", "AT", 48.21, 16.37),
    ("Luxembourg", "LU", 49.61, 6.13),
    ("Madrid", "ES", 40.42, -3.70),
    ("Barcelona", "ES", 41.39, 2.17),
    ("Lisbon", "PT", 38.72, -9.14),
    ("Rome", "IT", 41.90, 12.50),
    ("Milan", "IT", 45.46, 9.19),
    ("Stockholm", "SE", 59.33, 18.07),
    ("Oslo", "NO", 59.91, 10.75),
    ("Copenhagen", "DK", 55.68, 12.57),
    ("Helsinki", "FI", 60.17, 24.94),
    ("Warsaw", "PL", 52.23, 21.01),
    ("Prague", "CZ", 50.08, 14.44),
    ("Athens", "GR", 37.98, 23.73),
    ("Bucharest", "RO", 44.43, 26.10),
    ("Istanbul", "TR", 41.01, 28.98),
    ("New York", "US", 40.71, -74.01),
    ("Washington, DC", "US", 38.91, -77.04),
    ("Chicago", "US", 41.88, -87.63),
    ("Austin", "US", 30.27, -97.74),
    ("Denver", "US", 39.74, -104.99),
    ("Seattle", "US", 47.61, -122.33),
    ("San Francisco", "US", 37.77, -122.42),
    ("Los Angeles", "US", 34.05, -118.24),
    ("Toronto", "CA", 43.65, -79.38),
    ("Montreal", "CA", 45.50, -73.57),
    ("Vancouver", "CA", 49.28, -123.12),
    ("Mexico City", "MX", 19.43, -99.13),
    ("São Paulo", "BR", -23.55, -46.63),
    ("Buenos Aires", "AR", -34.60, -58.38),
    ("Santiago", "CL", -33.45, -70.67),
    ("Cairo", "EG", 30.04, 31.24),
    ("Lagos", "NG", 6.52, 3.38),
    ("Nairobi", "KE", -1.29, 36.82),
    ("Johannesburg", "ZA", -26.20, 28.05),
    ("Dubai", "AE", 25.20, 55.27),
    ("Tel Aviv", "IL", 32.09, 34.78),
    ("Mumbai", "IN", 19.08, 72.88),
    ("Bengaluru", "IN", 12.97, 77.59),
    ("Bangkok", "TH", 13.76, 100.50),
    ("Singapore", "SG", 1.35, 103.82),
    ("Hong Kong", "HK", 22.32, 114.17),
    ("Taipei", "TW", 25.03, 121.57),
    ("Seoul", "KR", 37.57, 126.98),
    ("Tokyo", "JP", 35.68, 139.77),
    ("Sydney", "AU", -33.87, 151.21),
    ("Melbourne", "AU", -37.81, 144.96),
    ("Auckland", "NZ", -36.85, 174.76),
];

/// Curated offline cities shown in the Map and Settings home picker.
#[must_use]
pub fn presets() -> Vec<HomeLocation> {
    PRESETS
        .iter()
        .map(|&(label, country, lat, lon)| HomeLocation {
            label: label.to_owned(),
            country: country.to_owned(),
            lat,
            lon,
        })
        .collect()
}

/// Offline guess for "you": Windows' region setting first, then the UTC offset.
#[must_use]
pub fn default_home(offset_secs: i64) -> HomeLocation {
    if let Some(code) = windows_geo_country()
        && let Some(loc) = preset_for_country(&code)
    {
        return loc;
    }
    home_for_offset(offset_secs)
}

fn preset_for_country(code: &str) -> Option<HomeLocation> {
    PRESETS
        .iter()
        .find(|&&(_, c, _, _)| c.eq_ignore_ascii_case(code))
        .map(|&(label, country, lat, lon)| HomeLocation {
            label: label.to_owned(),
            country: country.to_owned(),
            lat,
            lon,
        })
}

fn home_for_offset(offset_secs: i64) -> HomeLocation {
    let hours = (offset_secs as f64 / 3600.0).round() as i32;
    let label = match hours {
        -10..=-8 => "San Francisco",
        -7 => "Denver",
        -6 => "Chicago",
        -5..=-4 => "New York",
        -3..=-1 => "São Paulo",
        0 => "London",
        1..=2 => "Brussels",
        3..=4 => "Istanbul",
        5..=6 => "Mumbai",
        7..=8 => "Singapore",
        9 => "Tokyo",
        10..=12 => "Sydney",
        _ => "Brussels",
    };
    PRESETS
        .iter()
        .find(|&&(l, _, _, _)| l == label)
        .map(|&(label, country, lat, lon)| HomeLocation {
            label: label.to_owned(),
            country: country.to_owned(),
            lat,
            lon,
        })
        .expect("fallback preset exists")
}

#[cfg(windows)]
fn windows_geo_country() -> Option<String> {
    let subkey: Vec<u16> = r"Control Panel\International\Geo"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let value: Vec<u16> = "Name".encode_utf16().chain(Some(0)).collect();
    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: NUL-terminated UTF-16 strings and writable stack buffer sized in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    let code = s.trim_end_matches('\0').trim();
    (code.len() == 2 && code.is_ascii()).then(|| code.to_ascii_uppercase())
}

#[cfg(not(windows))]
fn windows_geo_country() -> Option<String> {
    None
}

/// Full English country name for an ISO 3166-1 alpha-2 code; falls back to `code`.
#[must_use]
pub fn country_name(code: &str) -> &str {
    match code {
        "AE" => "United Arab Emirates",
        "AR" => "Argentina",
        "AT" => "Austria",
        "AU" => "Australia",
        "BE" => "Belgium",
        "BG" => "Bulgaria",
        "BR" => "Brazil",
        "CA" => "Canada",
        "CH" => "Switzerland",
        "CL" => "Chile",
        "CN" => "China",
        "CO" => "Colombia",
        "CZ" => "Czechia",
        "DE" => "Germany",
        "DK" => "Denmark",
        "EE" => "Estonia",
        "EG" => "Egypt",
        "ES" => "Spain",
        "FI" => "Finland",
        "FR" => "France",
        "GB" => "United Kingdom",
        "GR" => "Greece",
        "HK" => "Hong Kong",
        "HR" => "Croatia",
        "HU" => "Hungary",
        "ID" => "Indonesia",
        "IE" => "Ireland",
        "IL" => "Israel",
        "IN" => "India",
        "IS" => "Iceland",
        "IT" => "Italy",
        "JP" => "Japan",
        "KE" => "Kenya",
        "KR" => "South Korea",
        "LT" => "Lithuania",
        "LU" => "Luxembourg",
        "LV" => "Latvia",
        "MX" => "Mexico",
        "MY" => "Malaysia",
        "NG" => "Nigeria",
        "NL" => "Netherlands",
        "NO" => "Norway",
        "NZ" => "New Zealand",
        "PH" => "Philippines",
        "PL" => "Poland",
        "PT" => "Portugal",
        "RO" => "Romania",
        "RU" => "Russia",
        "SA" => "Saudi Arabia",
        "SE" => "Sweden",
        "SG" => "Singapore",
        "SK" => "Slovakia",
        "TH" => "Thailand",
        "TR" => "Turkey",
        "TW" => "Taiwan",
        "UA" => "Ukraine",
        "US" => "United States",
        "VN" => "Vietnam",
        "ZA" => "South Africa",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_presets_resolve_known_codes() {
        let be = preset_for_country("be").unwrap();
        assert_eq!((be.label.as_str(), be.country.as_str()), ("Brussels", "BE"));
        assert!(preset_for_country("ZZ").is_none());
    }

    #[test]
    fn utc_offset_picks_sensible_default() {
        assert_eq!(home_for_offset(3600).label, "Brussels");
        assert_eq!(home_for_offset(0).label, "London");
        assert_eq!(home_for_offset(-5 * 3600).label, "New York");
        assert_eq!(home_for_offset(-8 * 3600).label, "San Francisco");
        assert_eq!(home_for_offset(9 * 3600).label, "Tokyo");
    }

    #[test]
    fn country_names_map_codes_and_fall_back() {
        assert_eq!(country_name("US"), "United States");
        assert_eq!(country_name("NL"), "Netherlands");
        assert_eq!(country_name("ZZ"), "ZZ");
    }
}
