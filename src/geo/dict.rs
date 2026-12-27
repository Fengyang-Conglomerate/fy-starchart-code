//! Offline country/region and major city dictionary mapping public GitHub user `location` strings to ISO 3166-1 alpha-2 codes.
//!
//! Hand-curated from public geographic knowledge and ISO 3166-1 standard codes with no restricted third-party database dependencies.

use crate::refined::CountryCodeStr;

/// Resolves a GitHub user's public `location` text into a statically verified `fy-refine` ISO 3166-1 alpha-2 code slice.
///
/// Resolution uses a two-stage matcher:
/// 1. Exact matching on segments split by commas/slashes from right to left (country/state suffix first, with preceding-city disambiguation for US two-letter state codes colliding with ISO2 country codes).
/// 2. Substring matching across the normalized string (ASCII rules enforce word boundaries so `"Indiana"` does not match `"india"`, while non-ASCII/CJK terms allow direct substring matching).
#[must_use]
pub fn resolve_country_code(raw: &str) -> Option<&'static CountryCodeStr> {
    resolve_iso2(raw).and_then(|code| CountryCodeStr::try_from_ref(code).ok())
}

/// Resolves a GitHub user's public `location` text into an ISO 3166-1 alpha-2 two-letter country/region code.
///
/// Resolution uses a two-stage matcher:
/// 1. Exact matching on segments split by commas/slashes from right to left (country/state suffix first, disambiguating US state codes colliding with ISO2 codes such as `CA`/`IL`/`CO`/`IN`/`DE`/`AR`/`ID`/`MO` using preceding city context).
/// 2. Substring matching across the normalized string (ASCII rules enforce word boundaries, while non-ASCII/CJK terms allow direct substring matching).
#[must_use]
pub fn resolve_iso2(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Preserve original casing for ambiguous 2-letter codes (such as `"NO"` vs `"no"`) before lowercasing segments
    let raw_segments: Vec<&str> = trimmed
        .split([',', '/', '|', ';', '·', '，', '、'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let segments: Vec<String> = raw_segments.iter().map(|s| s.to_lowercase()).collect();

    // Stage 1A: exact country/region matching from right to left (disambiguating US state vs ISO2 collisions first)
    for (idx, seg_owned) in segments.iter().enumerate().rev() {
        let seg = seg_owned.as_str();
        // Disambiguation: `CA`/`IL`/`CO`/`IN`/`DE`/`AR`/`ID`/`MO` in `<US city>, <US state>` refer to US states rather than ISO2 countries
        if is_us_state_iso2_conflict(seg)
            && idx > 0
            && segments[..idx]
                .iter()
                .any(|prev| exact_city_or_subdivision(prev) == Some("US"))
        {
            return Some("US");
        }
        // Bare `"no"` / `"No"` / `"Earth, no"` are commonly negation/placeholder strings; match Norway only as an uppercase `"NO"` suffix after non-noise text
        if seg == "no" {
            if idx > 0
                && raw_segments[idx] == "NO"
                && !segments[..idx]
                    .iter()
                    .any(|prev| is_non_geo_noise(prev.as_str()))
            {
                return Some("NO");
            }
            continue;
        }
        if let Some(code) = exact_country_or_region(seg) {
            return Some(code);
        }
    }

    // Stage 1B: exact matching for major cities, provinces, and non-colliding state abbreviations
    for seg_owned in segments.iter().rev() {
        if let Some(code) = exact_city_or_subdivision(seg_owned.as_str()) {
            return Some(code);
        }
    }

    // Stage 2: whole-string keyword matching (ASCII rules enforce word boundaries so "Indiana" never matches "india")
    let lower = trimmed.to_lowercase();
    for &(needle, code) in SUBSTRING_RULES {
        if matches_substring_rule(&lower, needle) {
            return Some(code);
        }
    }

    None
}

/// US two-letter state abbreviations colliding with ISO 3166-1 alpha-2 country codes (for `<US city>, <ST>` disambiguation).
#[must_use]
fn is_us_state_iso2_conflict(seg: &str) -> bool {
    matches!(seg, "ca" | "il" | "co" | "in" | "de" | "ar" | "id" | "mo")
}

/// Common non-geographic placeholder words to prevent strings like `"Earth, NO"` from matching a country code.
#[must_use]
fn is_non_geo_noise(seg: &str) -> bool {
    matches!(
        seg,
        "earth" | "world" | "remote" | "internet" | "nowhere" | "none" | "n/a" | "na" | "unknown"
    )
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
#[allow(clippy::too_many_lines)]
fn exact_country_or_region(seg: &str) -> Option<&'static str> {
    match seg {
        // East Asia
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
        "jp" | "jpn" | "japan" | "日本" | "にほん" => Some("JP"),
        "kr" | "kor" | "south korea" | "korea" | "republic of korea" | "韩国" | "한국" => {
            Some("KR")
        }
        "mng" | "mongolia" | "蒙古" | "蒙古国" => Some("MN"),
        // North America & Greenland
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
        "gl" | "grl" | "greenland" | "kalaallit nunaat" | "格陵兰" => Some("GL"),
        // Europe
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
        "nor" | "norway" | "norge" | "挪威" => Some("NO"),
        "fi" | "fin" | "finland" | "suomi" | "芬兰" => Some("FI"),
        "dk" | "dnk" | "denmark" | "danmark" | "丹麦" => Some("DK"),
        "isl" | "iceland" | "ísland" | "冰岛" => Some("IS"),
        "pl" | "pol" | "poland" | "polska" | "波兰" => Some("PL"),
        "es" | "esp" | "spain" | "españa" | "西班牙" => Some("ES"),
        "it" | "ita" | "italy" | "italia" | "意大利" => Some("IT"),
        "pt" | "prt" | "portugal" | "葡萄牙" => Some("PT"),
        "be" | "bel" | "belgium" | "belgië" | "belgique" | "比利时" => Some("BE"),
        "lu" | "lux" | "luxembourg" | "卢森堡" => Some("LU"),
        "at" | "aut" | "austria" | "österreich" | "奥地利" => Some("AT"),
        "cz" | "cze" | "czechia" | "czech republic" | "捷克" => Some("CZ"),
        "sk" | "svk" | "slovakia" | "slovensko" | "斯洛伐克" => Some("SK"),
        "hu" | "hun" | "hungary" | "magyarország" | "匈牙利" => Some("HU"),
        "ro" | "rou" | "romania" | "românia" | "罗马尼亚" => Some("RO"),
        "bg" | "bgr" | "bulgaria" | "българия" | "保加利亚" => Some("BG"),
        "gr" | "grc" | "greece" | "hellas" | "ελλάδα" | "希腊" => Some("GR"),
        "si" | "svn" | "slovenia" | "slovenija" | "斯洛文尼亚" => Some("SI"),
        "hr" | "hrv" | "croatia" | "hrvatska" | "克罗地亚" => Some("HR"),
        "rs" | "srb" | "serbia" | "srbija" | "塞尔维亚" => Some("RS"),
        "ee" | "est" | "estonia" | "eesti" | "爱沙尼亚" => Some("EE"),
        "lv" | "lva" | "latvia" | "latvija" | "拉脱维亚" => Some("LV"),
        "lt" | "ltu" | "lithuania" | "lietuva" | "立陶宛" => Some("LT"),
        "by" | "blr" | "belarus" | "白俄罗斯" => Some("BY"),
        "ua" | "ukr" | "ukraine" | "україна" | "乌克兰" => Some("UA"),
        "ru" | "rus" | "russia" | "russian federation" | "россия" | "俄罗斯" => Some("RU"),
        // South Asia / Central Asia / Middle East / Caucasus
        "in" | "ind" | "india" | "印度" => Some("IN"),
        "pk" | "pak" | "pakistan" | "巴基斯坦" => Some("PK"),
        "bd" | "bgd" | "bangladesh" | "孟加拉国" => Some("BD"),
        "lk" | "lka" | "sri lanka" | "斯里兰卡" => Some("LK"),
        "np" | "npl" | "nepal" | "尼泊尔" => Some("NP"),
        "kz" | "kaz" | "kazakhstan" | "哈萨克斯坦" => Some("KZ"),
        "uz" | "uzb" | "uzbekistan" | "乌兹别克斯坦" => Some("UZ"),
        "il" | "isr" | "israel" | "以色列" => Some("IL"),
        "tr" | "tur" | "turkey" | "türkiye" | "土耳其" => Some("TR"),
        "ae" | "are" | "uae" | "united arab emirates" | "阿联酋" => Some("AE"),
        "sa" | "sau" | "saudi arabia" | "ksa" | "沙特阿拉伯" | "沙特" => Some("SA"),
        "ir" | "irn" | "iran" | "伊朗" => Some("IR"),
        "iq" | "irq" | "iraq" | "伊拉克" => Some("IQ"),
        "jo" | "jor" | "jordan" | "约旦" => Some("JO"),
        "lb" | "lbn" | "lebanon" | "黎巴嫩" => Some("LB"),
        "qa" | "qat" | "qatar" | "卡塔尔" => Some("QA"),
        "kw" | "kwt" | "kuwait" | "科威特" => Some("KW"),
        "om" | "omn" | "oman" | "阿曼" => Some("OM"),
        "bh" | "bhr" | "bahrain" | "巴林" => Some("BH"),
        "arm" | "armenia" | "亚美尼亚" => Some("AM"),
        "geo" | "republic of georgia" | "格鲁吉亚" => Some("GE"),
        "aze" | "azerbaijan" | "阿塞拜疆" => Some("AZ"),
        // Southeast Asia / Oceania
        "sg" | "sgp" | "singapore" | "新加坡" => Some("SG"),
        "id" | "idn" | "indonesia" | "印度尼西亚" | "印尼" => Some("ID"),
        "vn" | "vnm" | "vietnam" | "viet nam" | "越南" => Some("VN"),
        "th" | "tha" | "thailand" | "泰国" => Some("TH"),
        "my" | "mys" | "malaysia" | "马来西亚" => Some("MY"),
        "ph" | "phl" | "philippines" | "菲律宾" => Some("PH"),
        "kh" | "khm" | "cambodia" | "柬埔寨" => Some("KH"),
        "mm" | "mmr" | "myanmar" | "burma" | "缅甸" => Some("MM"),
        "lao" | "laos" | "老挝" => Some("LA"),
        "bn" | "brn" | "brunei" | "文莱" => Some("BN"),
        "au" | "aus" | "australia" | "澳大利亚" | "澳洲" => Some("AU"),
        "nz" | "nzl" | "new zealand" | "新西兰" => Some("NZ"),
        // Latin America
        "br" | "bra" | "brazil" | "brasil" | "巴西" => Some("BR"),
        "ar" | "arg" | "argentina" | "阿根廷" => Some("AR"),
        "cl" | "chl" | "chile" | "智利" => Some("CL"),
        "co" | "col" | "colombia" | "哥伦比亚" => Some("CO"),
        "pe" | "per" | "peru" | "perú" | "秘鲁" => Some("PE"),
        "uy" | "ury" | "uruguay" | "乌拉圭" => Some("UY"),
        "ve" | "ven" | "venezuela" | "委内瑞拉" => Some("VE"),
        "ec" | "ecu" | "ecuador" | "厄瓜多尔" => Some("EC"),
        "cr" | "cri" | "costa rica" | "哥斯达黎加" => Some("CR"),
        "pan" | "panama" | "panamá" | "巴拿马" => Some("PA"),
        "dom" | "dominican republic" | "多米尼加" => Some("DO"),
        "cu" | "cub" | "cuba" | "古巴" => Some("CU"),
        "gt" | "gtm" | "guatemala" | "危地马拉" => Some("GT"),
        "bo" | "bol" | "bolivia" | "玻利维亚" => Some("BO"),
        "py" | "pry" | "paraguay" | "巴拉圭" => Some("PY"),
        "pr" | "pri" | "puerto rico" | "波多黎各" => Some("PR"),
        // Africa
        "za" | "zaf" | "south africa" | "南非" => Some("ZA"),
        "eg" | "egy" | "egypt" | "埃及" => Some("EG"),
        "ng" | "nga" | "nigeria" | "尼日利亚" => Some("NG"),
        "ke" | "ken" | "kenya" | "肯尼亚" => Some("KE"),
        "mar" | "morocco" | "摩洛哥" => Some("MA"),
        "tun" | "tunisia" | "突尼斯" => Some("TN"),
        "dz" | "dza" | "algeria" | "阿尔及利亚" => Some("DZ"),
        "gh" | "gha" | "ghana" | "加纳" => Some("GH"),
        "et" | "eth" | "ethiopia" | "埃塞俄比亚" => Some("ET"),
        _ => None,
    }
}

/// Exact matcher for major cities and non-colliding state/province abbreviations (mutually disjoint from [`exact_country_or_region`]).
#[allow(clippy::too_many_lines)]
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
        // Major US cities, tech hubs, and non-colliding state names/abbreviations
        "san francisco" | "sf" | "bay area" | "silicon valley" | "palo alto" | "mountain view"
        | "san jose" | "cupertino" | "san diego" | "berkeley" | "irvine" | "sunnyvale"
        | "santa clara" | "menlo park" | "redwood city" | "santa monica" | "pasadena"
        | "sacramento" | "oakland" | "fremont" | "santa barbara" | "san mateo" | "stanford"
        | "santa cruz" | "los angeles" | "la" | "seattle" | "bellevue" | "redmond" | "kirkland"
        | "new york" | "new york city" | "nyc" | "brooklyn" | "manhattan" | "boston" | "austin"
        | "dallas" | "houston" | "san antonio" | "chicago" | "evanston" | "urbana"
        | "champaign" | "naperville" | "denver" | "boulder" | "colorado springs"
        | "fort collins" | "portland" | "atlanta" | "miami" | "tampa" | "orlando" | "phoenix"
        | "philadelphia" | "pittsburgh" | "detroit" | "ann arbor" | "minneapolis" | "raleigh"
        | "durham" | "charlotte" | "nashville" | "salt lake city" | "las vegas" | "new orleans"
        | "baltimore" | "columbus" | "cincinnati" | "cleveland" | "madison" | "milwaukee"
        | "st. louis" | "saint louis" | "kansas city" | "boise" | "wilmington" | "little rock"
        | "indianapolis" | "west lafayette" | "bloomington" | "south bend" | "jersey city"
        | "hoboken" | "princeton" | "new haven" | "providence" | "richmond" | "arlington"
        | "reston" | "mclean" | "fairfax" | "washington dc" | "washington d.c." | "california"
        | "texas" | "washington" | "massachusetts" | "illinois" | "indiana" | "colorado"
        | "florida" | "virginia" | "oregon" | "michigan" | "minnesota" | "ohio"
        | "pennsylvania" | "north carolina" | "new jersey" | "arizona" | "maryland"
        | "wisconsin" | "tennessee" | "utah" | "nevada" | "connecticut" | "missouri"
        | "delaware" | "arkansas" | "idaho" | "ny" | "wa" | "tx" | "ma" | "fl" | "va" | "pa"
        | "oh" | "nc" | "ga" | "nj" | "mi" | "mn" | "wi" | "az" | "ut" | "nv" | "ct" | "md"
        | "tn" | "dc" | "旧金山" | "纽约" | "西雅图" | "洛杉矶" | "硅谷" | "波士顿" | "芝加哥"
        | "丹佛" | "圣迭戈" | "奥斯汀" => Some("US"),
        // Greenland
        "nuuk" => Some("GL"),
        // Canada
        "toronto" | "vancouver" | "montreal" | "montréal" | "ottawa" | "waterloo" | "calgary"
        | "edmonton" | "ontario" | "quebec" | "british columbia" | "多伦多" | "温哥华" => {
            Some("CA")
        }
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
        "oslo" | "trondheim" | "bergen" | "stavanger" | "tromsø" => Some("NO"),
        "helsinki" | "espoo" | "tampere" => Some("FI"),
        "copenhagen" | "københavn" | "aarhus" => Some("DK"),
        "reykjavik" | "reykjavík" => Some("IS"),
        "warsaw" | "warszawa" | "krakow" | "kraków" | "wroclaw" | "wrocław" | "gdansk" => {
            Some("PL")
        }
        "madrid" | "barcelona" | "valencia" | "seville" | "bilbao" => Some("ES"),
        "milan" | "milano" | "rome" | "roma" | "turin" | "torino" | "bologna" => Some("IT"),
        "lisbon" | "lisboa" | "porto" => Some("PT"),
        "brussels" | "bruxelles" | "antwerp" | "ghent" => Some("BE"),
        "vienna" | "wien" | "graz" => Some("AT"),
        "prague" | "praha" | "brno" => Some("CZ"),
        "bratislava" | "kosice" => Some("SK"),
        "budapest" => Some("HU"),
        "bucharest" | "bucurești" | "cluj" | "cluj-napoca" | "timisoara" => Some("RO"),
        "sofia" | "plovdiv" => Some("BG"),
        "athens" | "thessaloniki" => Some("GR"),
        "ljubljana" => Some("SI"),
        "zagreb" | "split" => Some("HR"),
        "belgrade" | "beograd" | "novi sad" => Some("RS"),
        "tallinn" | "tartu" => Some("EE"),
        "riga" => Some("LV"),
        "vilnius" | "kaunas" => Some("LT"),
        "minsk" => Some("BY"),
        "kyiv" | "kiev" | "lviv" | "kharkiv" => Some("UA"),
        "moscow" | "москва" | "saint petersburg" | "st. petersburg" | "novosibirsk" => {
            Some("RU")
        }
        // Major Asia-Pacific & Middle East cities
        "tokyo" | "osaka" | "kyoto" | "yokohama" | "fukuoka" | "sapporo" | "nagoya" | "东京"
        | "東京" | "大阪" | "京都" => Some("JP"),
        "seoul" | "busan" | "pangyo" | "daejeon" | "首尔" | "서울" => Some("KR"),
        "ulaanbaatar" => Some("MN"),
        "bengaluru" | "bangalore" | "hyderabad" | "mumbai" | "delhi" | "new delhi" | "pune"
        | "chennai" | "noida" | "gurgaon" => Some("IN"),
        "karachi" | "lahore" | "islamabad" => Some("PK"),
        "dhaka" => Some("BD"),
        "colombo" => Some("LK"),
        "kathmandu" => Some("NP"),
        "almaty" | "astana" => Some("KZ"),
        "tashkent" => Some("UZ"),
        "sydney" | "melbourne" | "brisbane" | "perth" | "adelaide" | "canberra" | "悉尼"
        | "墨尔本" => Some("AU"),
        "auckland" | "wellington" | "christchurch" => Some("NZ"),
        "jakarta" | "bandung" | "surabaya" => Some("ID"),
        "hanoi" | "ho chi minh" | "ho chi minh city" | "saigon" => Some("VN"),
        "bangkok" | "chiang mai" => Some("TH"),
        "kuala lumpur" | "penang" => Some("MY"),
        "manila" => Some("PH"),
        "phnom penh" => Some("KH"),
        "yangon" => Some("MM"),
        "vientiane" => Some("LA"),
        "riyadh" | "jeddah" => Some("SA"),
        "tehran" => Some("IR"),
        "baghdad" => Some("IQ"),
        "amman" => Some("JO"),
        "beirut" => Some("LB"),
        "doha" => Some("QA"),
        "muscat" => Some("OM"),
        "yerevan" => Some("AM"),
        "tbilisi" => Some("GE"),
        "baku" => Some("AZ"),
        // Latin America / Middle East / Africa
        "são paulo" | "sao paulo" | "rio de janeiro" | "belo horizonte" | "curitiba" => Some("BR"),
        "buenos aires" => Some("AR"),
        "santiago" => Some("CL"),
        "bogota" | "bogotá" | "medellin" | "medellín" => Some("CO"),
        "lima" => Some("PE"),
        "montevideo" => Some("UY"),
        "caracas" => Some("VE"),
        "quito" | "guayaquil" => Some("EC"),
        "santo domingo" => Some("DO"),
        "havana" => Some("CU"),
        "la paz" => Some("BO"),
        "asuncion" | "asunción" => Some("PY"),
        "san juan" => Some("PR"),
        "tel aviv" | "jerusalem" | "haifa" => Some("IL"),
        "istanbul" | "ankara" | "izmir" => Some("TR"),
        "dubai" | "abu dhabi" => Some("AE"),
        "cape town" | "johannesburg" => Some("ZA"),
        "cairo" => Some("EG"),
        "lagos" => Some("NG"),
        "nairobi" => Some("KE"),
        "casablanca" | "rabat" => Some("MA"),
        "tunis" => Some("TN"),
        "algiers" => Some("DZ"),
        "accra" => Some("GH"),
        "addis ababa" => Some("ET"),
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
    ("格陵兰", "GL"),
    ("罗马尼亚", "RO"),
    ("匈牙利", "HU"),
    ("希腊", "GR"),
    ("斯洛伐克", "SK"),
    ("克罗地亚", "HR"),
    ("塞尔维亚", "RS"),
    ("巴基斯坦", "PK"),
    ("沙特阿拉伯", "SA"),
    ("秘鲁", "PE"),
    ("united states", "US"),
    ("san francisco", "US"),
    ("silicon valley", "US"),
    ("new york", "US"),
    ("seattle", "US"),
    ("los angeles", "US"),
    ("san diego", "US"),
    ("california", "US"),
    ("cupertino", "US"),
    ("chicago", "US"),
    ("denver", "US"),
    ("indianapolis", "US"),
    ("united kingdom", "GB"),
    ("great britain", "GB"),
    ("hong kong", "HK"),
    ("south korea", "KR"),
    ("new zealand", "NZ"),
    ("south africa", "ZA"),
    ("saudi arabia", "SA"),
    ("sri lanka", "LK"),
    ("costa rica", "CR"),
    ("puerto rico", "PR"),
    ("singapore", "SG"),
    ("switzerland", "CH"),
    ("netherlands", "NL"),
    ("germany", "DE"),
    ("deutschland", "DE"),
    ("australia", "AU"),
    ("greenland", "GL"),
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
    ("iceland", "IS"),
    ("sweden", "SE"),
    ("norway", "NO"),
    ("poland", "PL"),
    ("romania", "RO"),
    ("hungary", "HU"),
    ("bulgaria", "BG"),
    ("greece", "GR"),
    ("slovakia", "SK"),
    ("slovenia", "SI"),
    ("croatia", "HR"),
    ("serbia", "RS"),
    ("estonia", "EE"),
    ("latvia", "LV"),
    ("lithuania", "LT"),
    ("belarus", "BY"),
    ("ukraine", "UA"),
    ("ireland", "IE"),
    ("vietnam", "VN"),
    ("thailand", "TH"),
    ("taiwan", "TW"),
    ("pakistan", "PK"),
    ("bangladesh", "BD"),
    ("kazakhstan", "KZ"),
    ("canada", "CA"),
    ("mexico", "MX"),
    ("brazil", "BR"),
    ("peru", "PE"),
    ("uruguay", "UY"),
    ("ecuador", "EC"),
    ("venezuela", "VE"),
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
    ("kenya", "KE"),
    ("morocco", "MA"),
];
