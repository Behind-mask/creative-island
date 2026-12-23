//! What was earned and spent: a list on this computer, in finance.json. Money is kept as whole
//! numbers of the currency's smallest unit (cents), never as a fraction, so sums are exact.

use std::time::Instant;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::days;
use crate::i18n::{self, Lang};
use crate::store::Store;

/// A code, how it is written, and how many digits come after the point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Currency {
    pub code: &'static str,
    pub sign: &'static str,
    pub digits: u32,
}

const fn currency(code: &'static str, sign: &'static str, digits: u32) -> Currency {
    Currency { code, sign, digits }
}

/// (the rupiah has cents by law only: nobody writes them)
pub const CURRENCIES: [Currency; 24] = [
    currency("USD", "$", 2), currency("EUR", "€", 2), currency("GBP", "£", 2), currency("IDR", "Rp", 0),
    currency("MYR", "RM", 2), currency("SGD", "S$", 2), currency("BRL", "R$", 2), currency("RUB", "₽", 2),
    currency("AED", "AED", 2), currency("SAR", "SAR", 2), currency("EGP", "E£", 2), currency("KWD", "KWD", 3),
    currency("INR", "₹", 2), currency("PKR", "Rs", 2), currency("BDT", "৳", 2), currency("JPY", "¥", 0),
    currency("CNY", "CN¥", 2), currency("KRW", "₩", 0), currency("THB", "฿", 2), currency("PHP", "₱", 2),
    currency("AUD", "A$", 2), currency("CAD", "C$", 2), currency("MXN", "MX$", 2), currency("TRY", "₺", 2),
];

impl Currency {
    pub fn from_code(code: &str) -> Option<Currency> {
        CURRENCIES.into_iter().find(|c| c.code.eq_ignore_ascii_case(code))
    }

    /// The one of the setting; "auto" is the usual one where the app's language is spoken.
    pub fn choose(setting: &str) -> Currency {
        Currency::from_code(setting).unwrap_or_else(|| {
            let code = match i18n::current() {
                Lang::En => "USD",
                Lang::Id => "IDR",
                Lang::Ms => "MYR",
                Lang::Ar => "AED",
                Lang::Ru => "RUB",
                Lang::Es => "EUR",
                Lang::Pt => "BRL",
            };
            Currency::from_code(code).unwrap_or(CURRENCIES[0])
        })
    }

    fn unit(&self) -> i64 {
        10i64.pow(self.digits)
    }

    /// The amount with a point and no other signs, as a file has it: "-1234.50".
    pub fn plain(&self, amount: i64) -> String {
        let (a, u) = (amount.unsigned_abs(), self.unit() as u64);
        let sign = if amount < 0 { "-" } else { "" };
        if self.digits == 0 { format!("{sign}{a}") } else { format!("{sign}{}.{:0w$}", a / u, a % u, w = self.digits as usize) }
    }

    /// The amount for people: "Rp 1.250.000", "$ 12.50" as "$12.50".
    pub fn show(&self, amount: i64) -> String {
        let (group, point) = if i18n::comma_decimals() { ('.', ',') } else { (',', '.') };
        let text = self.plain(amount.abs());
        let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
        let mut out = String::new();
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                out.push(group);
            }
            out.push(c);
        }
        if !part.is_empty() {
            out.push(point);
            out.push_str(part);
        }
        let space = if self.sign.chars().last().is_some_and(char::is_alphabetic) { "\u{a0}" } else { "" };
        format!("{}{}{space}{out}", if amount < 0 { "−" } else { "" }, self.sign)
    }

    /// "25k", "1.5 jt", "12,50" or "1.250.000" in the smallest unit. None: no such amount.
    pub fn read(&self, text: &str) -> Option<i64> {
        let text = text.trim().trim_start_matches(self.sign).trim_end_matches(self.sign).trim();
        let text = text.strip_prefix(self.code).or(text.strip_suffix(self.code)).unwrap_or(text).trim();
        let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(text.len());
        let (number, suffix) = (&text[..end], text[end..].trim().to_lowercase());
        let times = if suffix.is_empty() {
            0
        } else if i18n::words("finance.thousand").contains(&suffix.as_str()) {
            3
        } else if i18n::words("finance.million").contains(&suffix.as_str()) {
            6
        } else {
            return None;
        };
        let (whole, part) = split_number(number, self.digits == 3 || times > 0)?;
        // all in digits, so that nothing is rounded on the way
        let places = self.digits as usize + times;
        let part = part.trim_end_matches('0');
        if part.len() > places {
            return None;
        }
        let digits = format!("{whole}{part}{}", "0".repeat(places - part.len()));
        digits.parse::<i64>().ok().filter(|v| (1..=MOST).contains(v))
    }
}

const MOST: i64 = 1_000_000_000_000_000;

/// "1.250.000,5" as ("1250000", "5"). A single sign with three digits after it groups thousands
/// ("25.000"), unless `three` such digits are likely to be a fraction.
fn split_number(s: &str, three: bool) -> Option<(String, String)> {
    let signs: Vec<(usize, char)> = s.char_indices().filter(|(_, c)| !c.is_ascii_digit()).collect();
    if !s.starts_with(|c: char| c.is_ascii_digit()) || !s.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let grouped = |s: &str, by: char| {
        let mut parts = s.split(by);
        parts.next().is_some_and(|p| (1..=3).contains(&p.len())) && parts.all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
    };
    let Some(&(last, sign)) = signs.last() else { return Some((digits(s), String::new())) };
    let same = signs.iter().filter(|(_, c)| *c == sign).count();
    if same > 1 {
        // only thousands come more than once
        return (same == signs.len() && grouped(s, sign)).then(|| (digits(s), String::new()));
    }
    if signs.len() > 1 {
        return grouped(&s[..last], signs[0].1).then(|| (digits(&s[..last]), digits(&s[last..])));
    }
    if grouped(s, sign) && !three && !s.starts_with('0') {
        return Some((digits(s), String::new()));
    }
    Some((digits(&s[..last]), digits(&s[last..])))
}

// -- one entry ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Food,
    Transport,
    Shopping,
    Bills,
    Home,
    Health,
    Fun,
    /// Put aside: neither spent nor left over.
    Savings,
    Salary,
    Gift,
    #[default]
    Other,
}

impl Category {
    const ALL: [Category; 11] = [
        Category::Food, Category::Transport, Category::Shopping, Category::Bills, Category::Home, Category::Health,
        Category::Fun, Category::Savings, Category::Salary, Category::Gift, Category::Other,
    ];

    /// The ones to choose from.
    pub fn of(income: bool) -> &'static [Category] {
        if income { &Category::ALL[8..] } else { const { &[Category::Food, Category::Transport, Category::Shopping, Category::Bills, Category::Home, Category::Health, Category::Fun, Category::Savings, Category::Other] } }
    }

    pub fn key(self) -> &'static str {
        match self {
            Category::Food => "food",
            Category::Transport => "transport",
            Category::Shopping => "shopping",
            Category::Bills => "bills",
            Category::Home => "home",
            Category::Health => "health",
            Category::Fun => "fun",
            Category::Savings => "savings",
            Category::Salary => "salary",
            Category::Gift => "gift",
            Category::Other => "other",
        }
    }

    pub fn title(self) -> &'static str {
        i18n::t(match self {
            Category::Food => "category.food",
            Category::Transport => "category.transport",
            Category::Shopping => "category.shopping",
            Category::Bills => "category.bills",
            Category::Home => "category.home",
            Category::Health => "category.health",
            Category::Fun => "category.fun",
            Category::Savings => "category.savings",
            Category::Salary => "category.salary",
            Category::Gift => "category.gift",
            Category::Other => "category.other",
        })
    }

    /// Words that mean it.
    fn words(self) -> Vec<&'static str> {
        match self {
            Category::Other => Vec::new(),
            c => i18n::words(&format!("category.{}.words", c.key())),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Account {
    #[default]
    Cash,
    Bank,
    Card,
    Wallet,
}

impl Account {
    pub const ALL: [Account; 4] = [Account::Cash, Account::Bank, Account::Card, Account::Wallet];

    pub fn key(self) -> &'static str {
        match self {
            Account::Cash => "cash",
            Account::Bank => "bank",
            Account::Card => "card",
            Account::Wallet => "wallet",
        }
    }

    pub fn title(self) -> &'static str {
        i18n::t(match self {
            Account::Cash => "account.cash",
            Account::Bank => "account.bank",
            Account::Card => "account.card",
            Account::Wallet => "account.wallet",
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: u64,
    /// "2026-12-22"
    pub day: String,
    pub income: bool,
    /// In the currency's smallest unit, never below zero.
    pub amount: i64,
    pub currency: String,
    pub category: Category,
    pub account: Account,
    pub note: String,
}

/// What a line such as "coffee 25k" says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub income: bool,
    pub amount: Option<i64>,
    pub category: Category,
    pub note: String,
    pub yesterday: bool,
}

/// Read a line. What it does not say stays as usual: an expense, today.
pub fn read_line(line: &str, c: Currency) -> Draft {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    let mut d = Draft::default();
    let is = |w: &str, key: &str| i18n::words(key).iter().any(|x| x.to_lowercase() == w.to_lowercase());
    // the amount: the last word that is one, or two of them ("25 rb", "Rp 25.000")
    'found: for i in (0..words.len()).rev() {
        for n in [2, 1] {
            let Some(part) = words.get(i..i + n) else { continue };
            let text = part.join(" ");
            let sign = text.starts_with('+');
            if let Some(v) = c.read(text.trim_start_matches(['+', '-', '−'])) {
                (d.amount, d.income) = (Some(v), sign);
                words.drain(i..i + n);
                // a sign that stood by itself
                if i > 0 && (words[i - 1] == c.sign || words[i - 1].eq_ignore_ascii_case(c.code)) {
                    words.remove(i - 1);
                }
                break 'found;
            }
        }
    }
    if let Some(i) = words.iter().position(|w| is(w, "finance.yesterday")) {
        d.yesterday = true;
        words.remove(i);
    }
    d.note = words.join(" ");
    let has = |cat: &Category| words.iter().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        cat.words().iter().any(|x| x.to_lowercase() == w)
    });
    if let Some(cat) = Category::ALL.into_iter().find(has) {
        d.category = cat;
        d.income |= cat == Category::Salary;
    }
    if !Category::of(d.income).contains(&d.category) {
        d.category = Category::Other;
    }
    d
}

// -- all of them --------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Month {
    pub income: i64,
    pub expense: i64,
    pub savings: i64,
    pub count: usize,
}

impl Month {
    pub fn balance(&self) -> i64 {
        self.income - self.expense - self.savings
    }

    /// How much of the income is spent, in percent. None: there was no income.
    pub fn used(&self) -> Option<u32> {
        (self.income > 0).then(|| ((self.expense as i128 * 200 + self.income as i128) / (self.income as i128 * 2)).min(999) as u32)
    }
}

pub struct Finance {
    file: Store<Vec<Entry>>,
    pub currency: Currency,
}

impl Default for Finance {
    fn default() -> Self {
        Finance { file: Store::default(), currency: CURRENCIES[0] }
    }
}

impl Finance {
    pub fn load(&mut self, file: Store<Vec<Entry>>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<Vec<Entry>> {
        &mut self.file
    }

    /// Entries in the currency in use: sums of several would mean nothing.
    fn own(&self) -> impl Iterator<Item = &Entry> {
        self.file.get().iter().filter(|e| e.currency == self.currency.code)
    }

    pub fn month(&self, day: NaiveDate) -> Month {
        let key = format!("{:04}-{:02}-", day.year(), day.month());
        let mut m = Month::default();
        for e in self.own().filter(|e| e.day.starts_with(&key)) {
            m.count += 1;
            let sum = match (e.income, e.category) {
                (true, _) => &mut m.income,
                (false, Category::Savings) => &mut m.savings,
                _ => &mut m.expense,
            };
            *sum = sum.saturating_add(e.amount);
        }
        m
    }

    /// The latest first.
    pub fn latest(&self) -> Vec<&Entry> {
        let mut all: Vec<&Entry> = self.own().collect();
        all.sort_by(|a, b| b.day.cmp(&a.day).then(b.id.cmp(&a.id)));
        all
    }

    /// Keep an entry; its number and currency are given here.
    pub fn add(&mut self, now: Instant, e: Entry) -> u64 {
        let id = self.file.get().iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let currency = self.currency.code.to_string();
        self.file.change(now, |all| all.push(Entry { id, currency, ..e }));
        id
    }

    pub fn delete(&mut self, now: Instant, id: u64) {
        self.file.change(now, |all| all.retain(|e| e.id != id));
    }

    pub fn is_empty(&self) -> bool {
        self.file.get().is_empty()
    }

    /// The whole ledger, of every currency, for a spreadsheet: ledger.csv in the data folder.
    pub fn export(&self) -> Result<std::path::PathBuf, String> {
        let path = crate::store::data_dir().join("ledger.csv");
        crate::store::write_atomic(&path, to_csv(self.file.get()).as_bytes(), true).map_err(|e| format!("ledger.csv: {e}"))?;
        Ok(path)
    }
}

const COLUMNS: &str = "date,type,amount,currency,category,account,note";

/// A field of a CSV file. A spreadsheet would work out a note that begins like a formula: the
/// ' before it says that it is text.
fn field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r', '\'']) { format!("'{s}") } else { s.into() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

pub fn to_csv(all: &[Entry]) -> String {
    // (the mark at the start tells spreadsheets that it is UTF-8)
    let mut out = format!("\u{feff}{COLUMNS}\r\n");
    let mut all: Vec<&Entry> = all.iter().collect();
    all.sort_by(|a, b| a.day.cmp(&b.day).then(a.id.cmp(&b.id)));
    for e in all {
        let digits = Currency::from_code(&e.currency).unwrap_or(CURRENCIES[0]);
        let kind = if e.income { "income" } else { "expense" };
        out += &format!("{},{kind},{},{},{},{},{}\r\n", field(&e.day), digits.plain(e.amount), field(&e.currency), e.category.key(), e.account.key(), field(&e.note));
    }
    out
}

/// The day an entry gets.
pub fn day_of(time: f64, yesterday: bool) -> NaiveDate {
    days::plus(days::date(time), if yesterday { -1 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur(code: &str) -> Currency {
        Currency::from_code(code).unwrap()
    }

    #[test]
    fn amounts() {
        i18n::choose("id");
        for (code, text, want) in [
            ("IDR", "25k", Some(25_000)), ("IDR", "25rb", Some(25_000)), ("IDR", "25 ribu", Some(25_000)), ("IDR", "1,5jt", Some(1_500_000)),
            ("IDR", "1.5 juta", Some(1_500_000)), ("IDR", "Rp 25.000", Some(25_000)), ("IDR", "1.250.000", Some(1_250_000)), ("IDR", "25,000", Some(25_000)),
            ("IDR", "12.5", None), ("IDR", "1.2345k", None), ("IDR", "1.234k", Some(1234)), ("USD", "12.50", Some(1250)), ("USD", "$12.5", Some(1250)), ("USD", "12", Some(1200)),
            ("USD", "1,234.56", Some(123_456)), ("USD", "1.234,56", Some(123_456)), ("USD", "1,234", Some(123_400)), ("USD", "0.125", None),
            ("USD", "0.10", Some(10)), ("USD", "12.345.67", None), ("USD", "1,23,456", None), ("USD", "0", None), ("USD", "-5", None), ("USD", "5x", None), ("USD", ".", None), ("USD", "", None),
            ("USD", "99999999999999999999", None), ("KWD", "1.250", Some(1250)), ("KWD", "2", Some(2000)), ("EUR", "3€", Some(300)), ("EUR", "3 EUR", Some(300)),
        ] {
            assert_eq!(cur(code).read(text), want, "{code} {text}");
        }
        assert_eq!([cur("IDR").show(1_250_000), cur("USD").show(-123_456), cur("KWD").show(5)], ["Rp\u{a0}1.250.000", "−$1.234,56", "KWD\u{a0}0,005"]);
        i18n::choose("en");
        assert_eq!([cur("USD").show(123_456), cur("JPY").show(100)], ["$1,234.56", "¥100"]);
        assert_eq!((Currency::choose("auto").code, Currency::choose("eur").code), ("USD", "EUR"));
    }

    #[test]
    fn lines() {
        i18n::choose("en");
        let read = |s: &str| read_line(s, cur("IDR"));
        assert_eq!(read("coffee 25k"), Draft { amount: Some(25_000), category: Category::Food, note: "coffee".into(), ..Draft::default() });
        assert_eq!(read("25.000 bus to town yesterday"), Draft { amount: Some(25_000), category: Category::Transport, note: "bus to town".into(), yesterday: true, ..Draft::default() });
        let d = read("Salary December 8m");
        assert_eq!((d.income, d.amount, d.category, d.note.as_str()), (true, Some(8_000_000), Category::Salary, "Salary December"));
        let d = read("+50k sold a chair");
        assert_eq!((d.income, d.amount, d.category, d.note.as_str()), (true, Some(50_000), Category::Other, "sold a chair"));
        assert_eq!((read("lunch Rp 30.000").note, read("lunch Rp 30.000").amount), ("lunch".into(), Some(30_000)));
        assert_eq!((read("2 books 90k").amount, read("2 books 90k").note), (Some(90_000), "2 books".into()));
        assert_eq!((read("just words").amount, read("").note), (None, String::new()));
        i18n::choose("id");
        let d = read("kopi susu 25 rb kemarin");
        assert_eq!((d.amount, d.category, d.yesterday, d.note.as_str()), (Some(25_000), Category::Food, true, "kopi susu"));
        i18n::choose("en");
    }

    fn entry(day: &str, income: bool, amount: i64, category: Category, note: &str) -> Entry {
        Entry { day: day.into(), income, amount, category, note: note.into(), ..Entry::default() }
    }

    #[test]
    fn totals_of_a_month() {
        let mut f = Finance::default();
        let now = Instant::now();
        // 0.1 + 0.2, a thousand times: exact
        for _ in 0..1000 {
            f.add(now, entry("2026-12-01", false, 10, Category::Food, ""));
            f.add(now, entry("2026-12-31", false, 20, Category::Fun, ""));
        }
        f.add(now, entry("2026-12-15", true, 100_000, Category::Salary, ""));
        f.add(now, entry("2026-12-16", false, 20_000, Category::Savings, ""));
        f.add(now, entry("2026-11-30", false, 999, Category::Food, ""));
        let last = f.add(now, entry("2027-01-01", true, 999, Category::Gift, ""));
        let d = |s| days::from_key(s).unwrap();
        let m = f.month(d("2026-12-22"));
        assert_eq!(m, Month { income: 100_000, expense: 30_000, savings: 20_000, count: 2002 });
        assert_eq!((m.balance(), m.used()), (50_000, Some(30)));
        assert_eq!(f.month(d("2026-11-01")).used(), None);
        assert_eq!(f.latest()[0].id, last);
        f.currency = cur("EUR");
        assert_eq!(f.month(d("2026-12-22")), Month::default(), "another currency is another sum");
        f.currency = cur("USD");
        f.delete(now, last);
        assert_eq!(f.month(d("2027-01-01")).count, 0);
    }

    /// Fields of a CSV text, with quotes and line breaks in them.
    fn read_csv(s: &str) -> Vec<Vec<String>> {
        let (mut rows, mut row, mut f, mut inside) = (Vec::new(), Vec::new(), String::new(), false);
        let mut it = s.trim_start_matches('\u{feff}').chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '"' if inside && it.peek() == Some(&'"') => f.push(it.next().unwrap()),
                '"' => inside = !inside,
                ',' if !inside => row.push(std::mem::take(&mut f)),
                '\r' if !inside => {}
                '\n' if !inside => {
                    row.push(std::mem::take(&mut f));
                    rows.push(std::mem::take(&mut row));
                }
                c => f.push(c),
            }
        }
        rows
    }

    #[test]
    fn csv_round_trip() {
        let mut all = vec![
            entry("2026-12-01", false, 1250, Category::Food, "coffee, \"large\"\nwith milk"), entry("2026-12-02", true, 5, Category::Gift, "=1+1"),
            entry("2026-12-03", false, 25_000, Category::Other, "'quoted' é😀"),
        ];
        for (i, e) in all.iter_mut().enumerate() {
            (e.id, e.currency) = (i as u64 + 1, if i == 2 { "IDR" } else { "USD" }.into());
        }
        let text = to_csv(&all);
        assert!(text.contains("2026-12-02,income,0.05,USD,gift,cash,'=1+1\r\n"), "{text}");
        let rows = read_csv(&text);
        assert_eq!(rows[0].join(","), COLUMNS);
        for (row, e) in rows[1..].iter().zip(&all) {
            let back = Entry {
                id: e.id, day: row[0].clone(), income: row[1] == "income", currency: row[3].clone(),
                amount: row[2].replace('.', "").parse().unwrap(),
                category: Category::ALL.into_iter().find(|c| c.key() == row[4]).unwrap(),
                account: Account::ALL.into_iter().find(|a| a.key() == row[5]).unwrap(),
                note: row[6].strip_prefix('\'').unwrap_or(&row[6]).into(),
            };
            assert_eq!(back, *e);
        }
        assert_eq!(rows.len(), 4);
    }
}
