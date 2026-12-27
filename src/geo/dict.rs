//! Offline country/region and major city dictionary mapping public GitHub user `location` strings to ISO 3166-1 alpha-2 codes.
//!
//! Hand-curated from public geographic knowledge and ISO 3166-1 standard codes with no restricted third-party database dependencies.

use crate::refined::CountryCodeStr;

/// Resolves a GitHub user's public `location` text into a statically verified `fy-refine` ISO 3166-1 alpha-2 code slice.
///
/// Resolution uses a two-stage matcher:
/// 1. Exact matching on segments split by commas/slashes from right to left (country/state suffix first, avoiding city ambiguity such as `"London, Canada"` -> `CA`).
/// 2. Substring matching across the normalized string (ASCII rules enforce word boundaries so `"Indiana"` does not match `"india"`, while non-ASCII/CJK terms allow direct substring matching).
#[must_use]
pub fn resolve_country_code(raw: &str) -> Option<&'static CountryCodeStr> {
    resolve_iso2(raw).and_then(|code| CountryCodeStr::try_from_ref(code).ok())
}

/// Resolves a GitHub user's public `location` text into an ISO 3166-1 alpha-2 two-letter country/region code.
///
/// Resolution uses a two-stage matcher:
/// 1. Exact matching on segments split by commas/slashes from right to left (country/state suffix first, avoiding city ambiguity such as `"London, Canada"` -> `CA`).
/// 2. Substring matching across the normalized string (ASCII rules enforce word boundaries, while non-ASCII/CJK terms allow direct substring matching).
#[must_use]
pub fn resolve_iso2(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();

    // Stage 1: exact match on delimiter-split segments from right to left (country or state/province usually appears last).
    let segments: Vec<&str> = lower
        .split([',', '/', '|', ';', '·', '，', '、'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    for (idx, seg) in segments.iter().enumerate().rev() {
        // Disambiguation: `CA` in `<US city>, CA` refers to California rather than Canada (e.g. "San Francisco, CA").
        if *seg == "ca"
            && idx > 0
            && segments[..idx]
                .iter()
                .any(|prev| exact_city_or_subdivision(prev) == Some("US"))
        {
            return Some("US");
        }
        if let Some(code) = exact_country_or_region(seg) {
            return Some(code);
        }
    }
    for seg in segments.iter().rev() {
        if let Some(code) = exact_city_or_subdivision(seg) {
            return Some(code);
        }
    }

    // Stage 2: whole-string keyword matching (ASCII rules enforce word boundaries so "Indiana" never matches "india").
    for &(needle, code) in SUBSTRING_RULES {
        if matches_substring_rule(&lower, needle) {
            return Some(code);
        }
    }

    None
}

/// Matches a whole-string keyword rule: ASCII terms require non-alphabetic boundaries, while non-ASCII/CJK terms match directly as substrings.
fn matches_substring_rule(haystack: &str, needle: &str) -> bool {
    if !needle.is_ascii() {
        return haystack.contains(needle);
    }
    let bytes = haystack.as_bytes();
    let needle_len = needle.len();
    let mut start = 0_usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let end = pos + needle_len;
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphabetic();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphabetic();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Exact matcher for country/region full names, ISO alpha-2/alpha-3 codes, and common aliases.
fn exact_country_or_region(seg: &str) -> Option<&'static str> {
    match seg {
        "cn"
        | "chn"
        | "china"
        | "p.r.c"
        | "prc"
        | "p.r. china"
        | "people's republic of china"
        | "中国"
        | "中华人民共和国" => Some("CN"),
        "hk" | "hkg" | "hong kong" | "hongkong" | "香港" => Some("HK"),
        "tw" | "twn" | "taiwan" | "台湾" | "台灣" => Some("TW"),
        "mo" | "mac" | "macau" | "macao" | "澳门" | "澳門" => Some("MO"),
        "us"
        | "usa"
        | "u.s."
        | "u.s.a."
        | "united states"
        | "united states of america"
        | "america"
        | "美国" => Some("US"),
        "ca" | "can" | "canada" | "加拿大" => Some("CA"),
        "mx" | "mex" | "mexico" | "méxico" | "墨西哥" => Some("MX"),
        "gb" | "uk" | "u.k." | "gbr" | "united kingdom" | "great britain" | "england"
        | "scotland" | "wales" | "英国" => Some("GB"),
        "ie" | "irl" | "ireland" | "爱尔兰" => Some("IE"),
        "de" | "deu" | "germany" | "deutschland" | "德国" => Some("DE"),
        "fr" | "fra" | "france" | "法国" => Some("FR"),
        "nl" | "nld" | "netherlands" | "the netherlands" | "holland" | "nederland" | "荷兰" => {
            Some("NL")
        }
        "ch" | "che" | "switzerland" | "schweiz" | "suisse" | "瑞士" => Some("CH"),
        "se" | "swe" | "sweden" | "sverige" | "瑞典" => Some("SE"),
        "no" | "nor" | "norway" | "norge" | "挪威" => Some("NO"),
        "fi" | "fin" | "finland" | "suomi" | "芬兰" => Some("FI"),
        "dk" | "dnk" | "denmark" | "danmark" | "丹麦" => Some("DK"),
        "pl" | "pol" | "poland" | "polska" | "波兰" => Some("PL"),
        "es" | "esp" | "spain" | "españa" | "西班牙" => Some("ES"),
        "it" | "ita" | "italy" | "italia" | "意大利" => Some("IT"),
        "pt" | "prt" | "portugal" | "葡萄牙" => Some("PT"),
        "be" | "bel" | "belgium" | "belgië" | "belgique" | "比利时" => Some("BE"),
        "at" | "aut" | "austria" | "österreich" | "奥地利" => Some("AT"),
        "cz" | "cze" | "czechia" | "czech republic" | "捷克" => Some("CZ"),
        "ua" | "ukr" | "ukraine" | "україна" | "乌克兰" => Some("UA"),
        "ru" | "rus" | "russia" | "russian federation" | "россия" | "俄罗斯" => Some("RU"),
        "jp" | "jpn" | "japan" | "日本" | "にほん" => Some("JP"),
        "kr" | "kor" | "south korea" | "korea" | "republic of korea" | "韩国" | "한국" => {
            Some("KR")
        }
        "sg" | "sgp" | "singapore" | "新加坡" => Some("SG"),
        "in" | "ind" | "india" | "印度" => Some("IN"),
        "au" | "aus" | "australia" | "澳大利亚" | "澳洲" => Some("AU"),
        "nz" | "nzl" | "new zealand" | "新西兰" => Some("NZ"),
        "br" | "bra" | "brazil" | "brasil" | "巴西" => Some("BR"),
        "ar" | "arg" | "argentina" | "阿根廷" => Some("AR"),
        "cl" | "chl" | "chile" | "智利" => Some("CL"),
        "co" | "col" | "colombia" | "哥伦比亚" => Some("CO"),
        "cr" | "cri" | "costa rica" | "哥斯达黎加" => Some("CR"),
        "id" | "idn" | "indonesia" | "印度尼西亚" | "印尼" => Some("ID"),
        "vn" | "vnm" | "vietnam" | "viet nam" | "越南" => Some("VN"),
        "th" | "tha" | "thailand" | "泰国" => Some("TH"),
        "my" | "mys" | "malaysia" | "马来西亚" => Some("MY"),
        "ph" | "phl" | "philippines" | "菲律宾" => Some("PH"),
        "il" | "isr" | "israel" | "以色列" => Some("IL"),
        "tr" | "tur" | "turkey" | "türkiye" | "土耳其" => Some("TR"),
        "ae" | "are" | "uae" | "united arab emirates" | "阿联酋" => Some("AE"),
        "za" | "zaf" | "south africa" | "南非" => Some("ZA"),
        "eg" | "egy" | "egypt" | "埃及" => Some("EG"),
        "ng" | "nga" | "nigeria" | "尼日利亚" => Some("NG"),
        _ => None,
    }
}

/// Exact matcher for major cities and state/province abbreviations.
fn exact_city_or_subdivision(seg: &str) -> Option<&'static str> {
    match seg {
        // Major Chinese cities and provinces
        "beijing" | "peking" | "shanghai" | "shenzhen" | "guangzhou" | "hangzhou" | "chengdu"
        | "nanjing" | "wuhan" | "suzhou" | "xi'an" | "xian" | "chongqing" | "tianjin"
        | "changsha" | "hefei" | "xiamen" | "qingdao" | "dalian" | "zhengzhou" | "jinan"
        | "fuzhou" | "kunming" | "harbin" | "shenyang" | "guangdong" | "zhejiang" | "jiangsu"
        | "sichuan" | "hubei" | "fujian" | "shandong" | "北京" | "上海" | "深圳" | "广州"
        | "杭州" | "成都" | "南京" | "武汉" | "苏州" | "西安" | "重庆" | "天津" | "长沙"
        | "合肥" | "厦门" | "青岛" | "大连" => Some("CN"),
        "taipei" | "hsinchu" | "kaohsiung" | "taichung" | "台北" | "臺北" | "新竹" | "高雄" => {
            Some("TW")
        }
        // Major US cities and states
        "san francisco" | "sf" | "bay area" | "silicon valley" | "palo alto" | "mountain view"
        | "san jose" | "los angeles" | "la" | "seattle" | "new york" | "new york city" | "nyc"
        | "boston" | "austin" | "chicago" | "denver" | "portland" | "atlanta" | "miami"
        | "washington dc" | "washington d.c." | "california" | "texas" | "washington"
        | "massachusetts" | "illinois" | "indiana" | "indianapolis" | "colorado" | "florida"
        | "virginia" | "oregon" | "ny" | "wa" | "tx" | "ma" | "il" | "co" | "fl" | "va" | "pa"
        | "oh" | "nc" | "ga" | "旧金山" | "纽约" | "西雅图" | "洛杉矶" | "硅谷" | "波士顿" => {
            Some("US")
        }
        // Canada
        "toronto" | "vancouver" | "montreal" | "montréal" | "ottawa" | "waterloo" | "calgary"
        | "ontario" | "quebec" | "british columbia" | "多伦多" | "温哥华" => Some("CA"),
        // UK / Ireland
        "london" | "cambridge" | "oxford" | "manchester" | "edinburgh" | "bristol" | "glasgow"
        | "伦敦" => Some("GB"),
        "dublin" | "都柏林" => Some("IE"),
        // Major European cities
        "berlin" | "munich" | "münchen" | "hamburg" | "frankfurt" | "cologne" | "köln"
        | "stuttgart" | "karlsruhe" | "dresden" | "柏林" | "慕尼黑" => Some("DE"),
        "paris" | "lyon" | "toulouse" | "marseille" | "grenoble" | "巴黎" => Some("FR"),
        "amsterdam" | "rotterdam" | "utrecht" | "eindhoven" | "delft" | "阿姆斯特丹" => {
            Some("NL")
        }
        "zurich" | "zürich" | "geneva" | "genève" | "basel" | "lausanne" | "bern" | "苏黎世" => {
            Some("CH")
        }
        "stockholm" | "gothenburg" | "göteborg" | "malmö" | "uppsala" => Some("SE"),
        "oslo" | "trondheim" | "bergen" => Some("NO"),
        "helsinki" | "espoo" | "tampere" => Some("FI"),
        "copenhagen" | "københavn" | "aarhus" => Some("DK"),
        "warsaw" | "warszawa" | "krakow" | "kraków" | "wroclaw" | "wrocław" | "gdansk" => {
            Some("PL")
        }
        "madrid" | "barcelona" | "valencia" | "seville" | "bilbao" => Some("ES"),
        "milan" | "milano" | "rome" | "roma" | "turin" | "torino" | "bologna" => Some("IT"),
        "lisbon" | "lisboa" | "porto" => Some("PT"),
        "brussels" | "bruxelles" | "antwerp" | "ghent" => Some("BE"),
        "vienna" | "wien" | "graz" => Some("AT"),
        "prague" | "praha" | "brno" => Some("CZ"),
        "kyiv" | "kiev" | "lviv" | "kharkiv" => Some("UA"),
        "moscow" | "москва" | "saint petersburg" | "st. petersburg" | "novosibirsk" => {
            Some("RU")
        }
        // Major Asia-Pacific cities
        "tokyo" | "osaka" | "kyoto" | "yokohama" | "fukuoka" | "sapporo" | "nagoya" | "东京"
        | "東京" | "大阪" | "京都" => Some("JP"),
        "seoul" | "busan" | "pangyo" | "daejeon" | "首尔" | "서울" => Some("KR"),
        "bengaluru" | "bangalore" | "hyderabad" | "mumbai" | "delhi" | "new delhi" | "pune"
        | "chennai" | "noida" | "gurgaon" => Some("IN"),
        "sydney" | "melbourne" | "brisbane" | "perth" | "adelaide" | "canberra" | "悉尼"
        | "墨尔本" => Some("AU"),
        "auckland" | "wellington" | "christchurch" => Some("NZ"),
        "jakarta" | "bandung" | "surabaya" => Some("ID"),
        "hanoi" | "ho chi minh" | "ho chi minh city" | "saigon" => Some("VN"),
        "bangkok" | "chiang mai" => Some("TH"),
        "kuala lumpur" | "penang" => Some("MY"),
        "manila" => Some("PH"),
        // Latin America / Middle East / Africa
        "são paulo" | "sao paulo" | "rio de janeiro" | "belo horizonte" | "curitiba" => Some("BR"),
        "buenos aires" => Some("AR"),
        "santiago" => Some("CL"),
        "bogota" | "bogotá" | "medellin" | "medellín" => Some("CO"),
        "tel aviv" | "jerusalem" | "haifa" => Some("IL"),
        "istanbul" | "ankara" | "izmir" => Some("TR"),
        "dubai" | "abu dhabi" => Some("AE"),
        "cape town" | "johannesburg" => Some("ZA"),
        "cairo" => Some("EG"),
        "lagos" => Some("NG"),
        _ => None,
    }
}

/// Fallback whole-string substring table (longer terms and CJK entries first, covering comma-free inputs such as `"San Francisco Bay Area"` or joined CJK city/country names).
const SUBSTRING_RULES: &[(&str, &str)] = &[
    ("中国", "CN"),
    ("北京", "CN"),
    ("上海", "CN"),
    ("深圳", "CN"),
    ("广州", "CN"),
    ("杭州", "CN"),
    ("成都", "CN"),
    ("南京", "CN"),
    ("武汉", "CN"),
    ("苏州", "CN"),
    ("西安", "CN"),
    ("重庆", "CN"),
    ("香港", "HK"),
    ("台湾", "TW"),
    ("台灣", "TW"),
    ("台北", "TW"),
    ("新加坡", "SG"),
    ("日本", "JP"),
    ("东京", "JP"),
    ("東京", "JP"),
    ("韩国", "KR"),
    ("首尔", "KR"),
    ("美国", "US"),
    ("旧金山", "US"),
    ("硅谷", "US"),
    ("西雅图", "US"),
    ("纽约", "US"),
    ("加拿大", "CA"),
    ("英国", "GB"),
    ("伦敦", "GB"),
    ("德国", "DE"),
    ("柏林", "DE"),
    ("法国", "FR"),
    ("瑞士", "CH"),
    ("荷兰", "NL"),
    ("澳大利亚", "AU"),
    ("united states", "US"),
    ("san francisco", "US"),
    ("silicon valley", "US"),
    ("new york", "US"),
    ("seattle", "US"),
    ("los angeles", "US"),
    ("united kingdom", "GB"),
    ("great britain", "GB"),
    ("hong kong", "HK"),
    ("south korea", "KR"),
    ("new zealand", "NZ"),
    ("south africa", "ZA"),
    ("singapore", "SG"),
    ("switzerland", "CH"),
    ("netherlands", "NL"),
    ("germany", "DE"),
    ("deutschland", "DE"),
    ("australia", "AU"),
    ("indonesia", "ID"),
    ("malaysia", "MY"),
    ("philippines", "PH"),
    ("argentina", "AR"),
    ("colombia", "CO"),
    ("portugal", "PT"),
    ("belgium", "BE"),
    ("austria", "AT"),
    ("finland", "FI"),
    ("denmark", "DK"),
    ("sweden", "SE"),
    ("norway", "NO"),
    ("poland", "PL"),
    ("ukraine", "UA"),
    ("ireland", "IE"),
    ("vietnam", "VN"),
    ("thailand", "TH"),
    ("taiwan", "TW"),
    ("canada", "CA"),
    ("mexico", "MX"),
    ("brazil", "BR"),
    ("france", "FR"),
    ("spain", "ES"),
    ("italy", "IT"),
    ("japan", "JP"),
    ("tokyo", "JP"),
    ("seoul", "KR"),
    ("india", "IN"),
    ("bengaluru", "IN"),
    ("bangalore", "IN"),
    ("china", "CN"),
    ("beijing", "CN"),
    ("shanghai", "CN"),
    ("shenzhen", "CN"),
    ("hangzhou", "CN"),
    ("london", "GB"),
    ("berlin", "DE"),
    ("munich", "DE"),
    ("paris", "FR"),
    ("zurich", "CH"),
    ("zürich", "CH"),
    ("amsterdam", "NL"),
    ("stockholm", "SE"),
    ("toronto", "CA"),
    ("vancouver", "CA"),
    ("sydney", "AU"),
    ("melbourne", "AU"),
    ("russia", "RU"),
    ("moscow", "RU"),
    ("israel", "IL"),
    ("turkey", "TR"),
];
