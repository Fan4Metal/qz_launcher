//! The country of a server's address, from DB-IP's "IP to Country Lite"
//! (CC BY 4.0) built into the program by `tools/geoip.py`: no network, a
//! binary search over the embedded table. The layout is described there.

use std::net::Ipv4Addr;

static TABLE: &[u8] = include_bytes!("../assets/geoip.bin");
const MAGIC: &[u8] = b"QZGEO1\0\0";

/// A country, as its ISO 3166 code in capitals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Country(pub [u8; 2]);

impl Country {
    pub fn code(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("??")
    }

    pub fn parse(code: &str) -> Option<Country> {
        let b = code.as_bytes();
        (b.len() == 2 && b.iter().all(u8::is_ascii_alphabetic))
            .then(|| Country([b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()]))
    }

    /// The country's name in the interface language; the code when unknown.
    pub fn name(&self) -> String {
        match NAMES.binary_search_by(|(code, ..)| code.as_bytes().cmp(&self.0[..])) {
            Ok(i) => tr!(NAMES[i].1, NAMES[i].2).to_owned(),
            Err(_) => self.code().to_owned(),
        }
    }
}

struct Table<'a> {
    count: usize,
    codes: &'a [u8],
    starts: &'a [u8],
    index: &'a [u8],
}

fn table() -> Option<Table<'static>> {
    let rest = TABLE.strip_prefix(MAGIC)?;
    let count = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let ncodes = *rest.get(4)? as usize;
    let codes = rest.get(5..5 + 2 * ncodes)?;
    let starts_at = 5 + 2 * ncodes;
    let starts = rest.get(starts_at..starts_at + 4 * count)?;
    let index = rest.get(starts_at + 4 * count..starts_at + 5 * count)?;
    Some(Table {
        count,
        codes,
        starts,
        index,
    })
}

/// The country of `ip`; `None` for private, reserved and unknown addresses.
pub fn country(ip: Ipv4Addr) -> Option<Country> {
    let t = table()?;
    let ip = u32::from(ip);
    let start = |i: usize| u32::from_le_bytes(t.starts[4 * i..4 * i + 4].try_into().unwrap());
    // The last range starting at or before `ip`.
    let (mut lo, mut hi) = (0usize, t.count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if start(mid) <= ip {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let i = lo.checked_sub(1)?;
    let k = t.index[i] as usize;
    let code = [*t.codes.get(2 * k)?, *t.codes.get(2 * k + 1)?];
    (code != *b"ZZ").then_some(Country(code))
}

/// Every country the table knows.
#[cfg(test)]
pub fn all() -> Vec<Country> {
    let t = table().expect("the geoip table");
    t.codes
        .chunks(2)
        .map(|c| Country([c[0], c[1]]))
        .filter(|c| c.0 != *b"ZZ")
        .collect()
}

/// ISO 3166 codes with the names in English and Russian, sorted by code.
static NAMES: &[(&str, &str, &str)] = &[
    ("AD", "Andorra", "Андорра"),
    ("AE", "United Arab Emirates", "ОАЭ"),
    ("AF", "Afghanistan", "Афганистан"),
    ("AG", "Antigua and Barbuda", "Антигуа и Барбуда"),
    ("AI", "Anguilla", "Ангилья"),
    ("AL", "Albania", "Албания"),
    ("AM", "Armenia", "Армения"),
    ("AO", "Angola", "Ангола"),
    ("AQ", "Antarctica", "Антарктида"),
    ("AR", "Argentina", "Аргентина"),
    ("AS", "American Samoa", "Американское Самоа"),
    ("AT", "Austria", "Австрия"),
    ("AU", "Australia", "Австралия"),
    ("AW", "Aruba", "Аруба"),
    ("AX", "Åland Islands", "Аландские острова"),
    ("AZ", "Azerbaijan", "Азербайджан"),
    ("BA", "Bosnia and Herzegovina", "Босния и Герцеговина"),
    ("BB", "Barbados", "Барбадос"),
    ("BD", "Bangladesh", "Бангладеш"),
    ("BE", "Belgium", "Бельгия"),
    ("BF", "Burkina Faso", "Буркина-Фасо"),
    ("BG", "Bulgaria", "Болгария"),
    ("BH", "Bahrain", "Бахрейн"),
    ("BI", "Burundi", "Бурунди"),
    ("BJ", "Benin", "Бенин"),
    ("BL", "Saint Barthélemy", "Сен-Бартелеми"),
    ("BM", "Bermuda", "Бермуды"),
    ("BN", "Brunei", "Бруней"),
    ("BO", "Bolivia", "Боливия"),
    ("BQ", "Caribbean Netherlands", "Карибские Нидерланды"),
    ("BR", "Brazil", "Бразилия"),
    ("BS", "Bahamas", "Багамы"),
    ("BT", "Bhutan", "Бутан"),
    ("BV", "Bouvet Island", "Остров Буве"),
    ("BW", "Botswana", "Ботсвана"),
    ("BY", "Belarus", "Беларусь"),
    ("BZ", "Belize", "Белиз"),
    ("CA", "Canada", "Канада"),
    ("CC", "Cocos Islands", "Кокосовые острова"),
    ("CD", "DR Congo", "ДР Конго"),
    ("CF", "Central African Republic", "ЦАР"),
    ("CG", "Congo", "Конго"),
    ("CH", "Switzerland", "Швейцария"),
    ("CI", "Côte d'Ivoire", "Кот-д’Ивуар"),
    ("CK", "Cook Islands", "Острова Кука"),
    ("CL", "Chile", "Чили"),
    ("CM", "Cameroon", "Камерун"),
    ("CN", "China", "Китай"),
    ("CO", "Colombia", "Колумбия"),
    ("CR", "Costa Rica", "Коста-Рика"),
    ("CU", "Cuba", "Куба"),
    ("CV", "Cape Verde", "Кабо-Верде"),
    ("CW", "Curaçao", "Кюрасао"),
    ("CY", "Cyprus", "Кипр"),
    ("CZ", "Czechia", "Чехия"),
    ("DE", "Germany", "Германия"),
    ("DJ", "Djibouti", "Джибути"),
    ("DK", "Denmark", "Дания"),
    ("DM", "Dominica", "Доминика"),
    ("DO", "Dominican Republic", "Доминиканская Республика"),
    ("DZ", "Algeria", "Алжир"),
    ("EC", "Ecuador", "Эквадор"),
    ("EE", "Estonia", "Эстония"),
    ("EG", "Egypt", "Египет"),
    ("ER", "Eritrea", "Эритрея"),
    ("ES", "Spain", "Испания"),
    ("ET", "Ethiopia", "Эфиопия"),
    ("FI", "Finland", "Финляндия"),
    ("FJ", "Fiji", "Фиджи"),
    ("FK", "Falkland Islands", "Фолклендские острова"),
    ("FM", "Micronesia", "Микронезия"),
    ("FO", "Faroe Islands", "Фарерские острова"),
    ("FR", "France", "Франция"),
    ("GA", "Gabon", "Габон"),
    ("GB", "United Kingdom", "Великобритания"),
    ("GD", "Grenada", "Гренада"),
    ("GE", "Georgia", "Грузия"),
    ("GF", "French Guiana", "Французская Гвиана"),
    ("GG", "Guernsey", "Гернси"),
    ("GH", "Ghana", "Гана"),
    ("GI", "Gibraltar", "Гибралтар"),
    ("GL", "Greenland", "Гренландия"),
    ("GM", "Gambia", "Гамбия"),
    ("GN", "Guinea", "Гвинея"),
    ("GP", "Guadeloupe", "Гваделупа"),
    ("GQ", "Equatorial Guinea", "Экваториальная Гвинея"),
    ("GR", "Greece", "Греция"),
    ("GS", "South Georgia", "Южная Георгия"),
    ("GT", "Guatemala", "Гватемала"),
    ("GU", "Guam", "Гуам"),
    ("GW", "Guinea-Bissau", "Гвинея-Бисау"),
    ("GY", "Guyana", "Гайана"),
    ("HK", "Hong Kong", "Гонконг"),
    (
        "HM",
        "Heard and McDonald Islands",
        "Острова Херд и Макдональд",
    ),
    ("HN", "Honduras", "Гондурас"),
    ("HR", "Croatia", "Хорватия"),
    ("HT", "Haiti", "Гаити"),
    ("HU", "Hungary", "Венгрия"),
    ("ID", "Indonesia", "Индонезия"),
    ("IE", "Ireland", "Ирландия"),
    ("IL", "Israel", "Израиль"),
    ("IM", "Isle of Man", "Остров Мэн"),
    ("IN", "India", "Индия"),
    (
        "IO",
        "British Indian Ocean Territory",
        "Британская территория в Индийском океане",
    ),
    ("IQ", "Iraq", "Ирак"),
    ("IR", "Iran", "Иран"),
    ("IS", "Iceland", "Исландия"),
    ("IT", "Italy", "Италия"),
    ("JE", "Jersey", "Джерси"),
    ("JM", "Jamaica", "Ямайка"),
    ("JO", "Jordan", "Иордания"),
    ("JP", "Japan", "Япония"),
    ("KE", "Kenya", "Кения"),
    ("KG", "Kyrgyzstan", "Киргизия"),
    ("KH", "Cambodia", "Камбоджа"),
    ("KI", "Kiribati", "Кирибати"),
    ("KM", "Comoros", "Коморы"),
    ("KN", "Saint Kitts and Nevis", "Сент-Китс и Невис"),
    ("KP", "North Korea", "КНДР"),
    ("KR", "South Korea", "Южная Корея"),
    ("KW", "Kuwait", "Кувейт"),
    ("KY", "Cayman Islands", "Каймановы острова"),
    ("KZ", "Kazakhstan", "Казахстан"),
    ("LA", "Laos", "Лаос"),
    ("LB", "Lebanon", "Ливан"),
    ("LC", "Saint Lucia", "Сент-Люсия"),
    ("LI", "Liechtenstein", "Лихтенштейн"),
    ("LK", "Sri Lanka", "Шри-Ланка"),
    ("LR", "Liberia", "Либерия"),
    ("LS", "Lesotho", "Лесото"),
    ("LT", "Lithuania", "Литва"),
    ("LU", "Luxembourg", "Люксембург"),
    ("LV", "Latvia", "Латвия"),
    ("LY", "Libya", "Ливия"),
    ("MA", "Morocco", "Марокко"),
    ("MC", "Monaco", "Монако"),
    ("MD", "Moldova", "Молдова"),
    ("ME", "Montenegro", "Черногория"),
    ("MF", "Saint Martin", "Сен-Мартен"),
    ("MG", "Madagascar", "Мадагаскар"),
    ("MH", "Marshall Islands", "Маршалловы Острова"),
    ("MK", "North Macedonia", "Северная Македония"),
    ("ML", "Mali", "Мали"),
    ("MM", "Myanmar", "Мьянма"),
    ("MN", "Mongolia", "Монголия"),
    ("MO", "Macao", "Макао"),
    (
        "MP",
        "Northern Mariana Islands",
        "Северные Марианские острова",
    ),
    ("MQ", "Martinique", "Мартиника"),
    ("MR", "Mauritania", "Мавритания"),
    ("MS", "Montserrat", "Монтсеррат"),
    ("MT", "Malta", "Мальта"),
    ("MU", "Mauritius", "Маврикий"),
    ("MV", "Maldives", "Мальдивы"),
    ("MW", "Malawi", "Малави"),
    ("MX", "Mexico", "Мексика"),
    ("MY", "Malaysia", "Малайзия"),
    ("MZ", "Mozambique", "Мозамбик"),
    ("NA", "Namibia", "Намибия"),
    ("NC", "New Caledonia", "Новая Каледония"),
    ("NE", "Niger", "Нигер"),
    ("NG", "Nigeria", "Нигерия"),
    ("NI", "Nicaragua", "Никарагуа"),
    ("NL", "Netherlands", "Нидерланды"),
    ("NO", "Norway", "Норвегия"),
    ("NP", "Nepal", "Непал"),
    ("NR", "Nauru", "Науру"),
    ("NU", "Niue", "Ниуэ"),
    ("NZ", "New Zealand", "Новая Зеландия"),
    ("OM", "Oman", "Оман"),
    ("PA", "Panama", "Панама"),
    ("PE", "Peru", "Перу"),
    ("PF", "French Polynesia", "Французская Полинезия"),
    ("PG", "Papua New Guinea", "Папуа — Новая Гвинея"),
    ("PH", "Philippines", "Филиппины"),
    ("PK", "Pakistan", "Пакистан"),
    ("PL", "Poland", "Польша"),
    ("PM", "Saint Pierre and Miquelon", "Сен-Пьер и Микелон"),
    ("PN", "Pitcairn Islands", "Острова Питкэрн"),
    ("PR", "Puerto Rico", "Пуэрто-Рико"),
    ("PS", "Palestine", "Палестина"),
    ("PT", "Portugal", "Португалия"),
    ("PW", "Palau", "Палау"),
    ("PY", "Paraguay", "Парагвай"),
    ("QA", "Qatar", "Катар"),
    ("RE", "Réunion", "Реюньон"),
    ("RO", "Romania", "Румыния"),
    ("RS", "Serbia", "Сербия"),
    ("RU", "Russia", "Россия"),
    ("RW", "Rwanda", "Руанда"),
    ("SA", "Saudi Arabia", "Саудовская Аравия"),
    ("SB", "Solomon Islands", "Соломоновы Острова"),
    ("SC", "Seychelles", "Сейшелы"),
    ("SD", "Sudan", "Судан"),
    ("SE", "Sweden", "Швеция"),
    ("SG", "Singapore", "Сингапур"),
    ("SH", "Saint Helena", "Остров Святой Елены"),
    ("SI", "Slovenia", "Словения"),
    ("SJ", "Svalbard and Jan Mayen", "Шпицберген и Ян-Майен"),
    ("SK", "Slovakia", "Словакия"),
    ("SL", "Sierra Leone", "Сьерра-Леоне"),
    ("SM", "San Marino", "Сан-Марино"),
    ("SN", "Senegal", "Сенегал"),
    ("SO", "Somalia", "Сомали"),
    ("SR", "Suriname", "Суринам"),
    ("SS", "South Sudan", "Южный Судан"),
    ("ST", "São Tomé and Príncipe", "Сан-Томе и Принсипи"),
    ("SV", "El Salvador", "Сальвадор"),
    ("SX", "Sint Maarten", "Синт-Мартен"),
    ("SY", "Syria", "Сирия"),
    ("SZ", "Eswatini", "Эсватини"),
    ("TC", "Turks and Caicos Islands", "Теркс и Кайкос"),
    ("TD", "Chad", "Чад"),
    ("TG", "Togo", "Того"),
    ("TH", "Thailand", "Таиланд"),
    ("TJ", "Tajikistan", "Таджикистан"),
    ("TK", "Tokelau", "Токелау"),
    ("TL", "Timor-Leste", "Восточный Тимор"),
    ("TM", "Turkmenistan", "Туркменистан"),
    ("TN", "Tunisia", "Тунис"),
    ("TO", "Tonga", "Тонга"),
    ("TR", "Türkiye", "Турция"),
    ("TT", "Trinidad and Tobago", "Тринидад и Тобаго"),
    ("TV", "Tuvalu", "Тувалу"),
    ("TW", "Taiwan", "Тайвань"),
    ("TZ", "Tanzania", "Танзания"),
    ("UA", "Ukraine", "Украина"),
    ("UG", "Uganda", "Уганда"),
    ("UM", "U.S. Outlying Islands", "Внешние малые острова США"),
    ("US", "United States", "США"),
    ("UY", "Uruguay", "Уругвай"),
    ("UZ", "Uzbekistan", "Узбекистан"),
    ("VA", "Vatican City", "Ватикан"),
    (
        "VC",
        "Saint Vincent and the Grenadines",
        "Сент-Винсент и Гренадины",
    ),
    ("VE", "Venezuela", "Венесуэла"),
    (
        "VG",
        "British Virgin Islands",
        "Британские Виргинские острова",
    ),
    ("VI", "U.S. Virgin Islands", "Виргинские острова США"),
    ("VN", "Vietnam", "Вьетнам"),
    ("VU", "Vanuatu", "Вануату"),
    ("WF", "Wallis and Futuna", "Уоллис и Футуна"),
    ("WS", "Samoa", "Самоа"),
    ("XK", "Kosovo", "Косово"),
    ("YE", "Yemen", "Йемен"),
    ("YT", "Mayotte", "Майотта"),
    ("ZA", "South Africa", "ЮАР"),
    ("ZM", "Zambia", "Замбия"),
    ("ZW", "Zimbabwe", "Зимбабве"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads() {
        let t = table().expect("assets/geoip.bin is valid");
        assert!(t.count > 100_000);
    }

    #[test]
    fn finds_countries() {
        // Well-known public resolvers: Google (US), Yandex (RU).
        assert_eq!(country(Ipv4Addr::new(8, 8, 8, 8)), Country::parse("US"));
        assert_eq!(country(Ipv4Addr::new(77, 88, 8, 8)), Country::parse("RU"));
        // Private and reserved addresses have none.
        assert_eq!(country(Ipv4Addr::new(192, 168, 1, 1)), None);
        assert_eq!(country(Ipv4Addr::new(0, 0, 0, 1)), None);
        assert_eq!(country(Ipv4Addr::new(255, 255, 255, 255)), None);
    }

    #[test]
    fn names_are_sorted_and_cover_the_table() {
        assert!(NAMES.windows(2).all(|w| w[0].0 < w[1].0));
        let t = table().unwrap();
        for k in t.codes.chunks(2) {
            let code = std::str::from_utf8(k).unwrap();
            assert!(
                code == "ZZ" || NAMES.iter().any(|(c, ..)| *c == code),
                "no name for {code}"
            );
        }
    }

    #[test]
    fn parses_codes() {
        assert_eq!(Country::parse("de"), Some(Country(*b"DE")));
        assert_eq!(Country::parse("DEU"), None);
        assert_eq!(Country::parse("1A"), None);
    }
}
