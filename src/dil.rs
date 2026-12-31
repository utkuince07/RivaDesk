//! Arayüz dili. Metinler kodda ve hatta Türkçedir; İngilizcede yalnızca gösterilirken çevrilir,
//! böylece karşı taraftan gelen bildirimler de okuyanın dilinde görünür. Sözlük: `assets/en.txt`.
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Sistem dili kodundan ("tr-TR") arayüz dili.
pub fn is_english(locale: &str) -> bool {
    !locale.to_lowercase().starts_with("tr")
}

struct Pattern {
    /// `{}` yerleri arasındaki sabit parçalar.
    parts: Vec<&'static str>,
    /// Yer `{!}` ise içindeki (ad, yol) çevrilmez.
    raw: Vec<bool>,
    to: &'static str,
    weight: usize,
}

struct Book {
    exact: HashMap<&'static str, &'static str>,
    patterns: Vec<Pattern>,
}

fn book() -> &'static Book {
    static BOOK: OnceLock<Book> = OnceLock::new();
    BOOK.get_or_init(|| {
        let mut b = Book { exact: HashMap::new(), patterns: vec![] };
        let text: &'static str = include_str!("../assets/en.txt");
        let mut lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
        while let (Some(tr), Some(en)) = (lines.next(), lines.next()) {
            let line = |s: &'static str| -> &'static str {
                if s.contains("\\n") { Box::leak(s.replace("\\n", "\n").into_boxed_str()) } else { s }
            };
            let (tr, en) = (line(tr), line(en));
            if !tr.contains("{}") && !tr.contains("{!}") {
                b.exact.insert(tr, en);
                continue;
            }
            let (mut parts, mut raw, mut rest) = (vec![], vec![], tr);
            while let Some(at) = rest.find('{') {
                parts.push(&rest[..at]);
                raw.push(rest[at..].starts_with("{!}"));
                rest = &rest[at + rest[at..].find('}').map_or(1, |n| n + 1)..];
            }
            parts.push(rest);
            let weight = parts.iter().map(|p| p.len()).sum();
            b.patterns.push(Pattern { parts, raw, to: en, weight });
        }
        // Daha çok sabit yazısı olan kalıp daha belirgindir.
        b.patterns.sort_by_key(|p| std::cmp::Reverse(p.weight));
        b
    })
}

impl Pattern {
    fn apply(&self, s: &str, depth: u8) -> Option<String> {
        let mut rest = s.strip_prefix(self.parts[0])?;
        let mut found = vec![];
        let n = self.raw.len();
        for (i, part) in self.parts[1..].iter().enumerate() {
            let at = if i + 1 == n { rest.strip_suffix(part)?.len() } else { rest.find(part)? };
            found.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
        let put = |i: usize| match self.raw[i] {
            true => Cow::Borrowed(found[i]),
            false => lookup(found[i], depth + 1),
        };
        let (mut out, mut to, mut next) = (String::new(), self.to, 0);
        while let Some(at) = to.find('{') {
            out.push_str(&to[..at]);
            let end = at + to[at..].find('}')?;
            // `{1}`: Türkçedeki ikinci yer; `{}`: sıradaki.
            let i = to[at + 1..end].parse().unwrap_or(next);
            next += 1;
            out.push_str(&put(i.min(n - 1)));
            to = &to[end + 1..];
        }
        Some(out + to)
    }
}

fn lookup(s: &str, depth: u8) -> Cow<'_, str> {
    let b = book();
    if let Some(en) = b.exact.get(s) {
        return Cow::Borrowed(en);
    }
    if depth > 4 || s.is_empty() || s.len() > 2000 {
        return Cow::Borrowed(s);
    }
    if let Some(out) = b.patterns.iter().find_map(|p| p.apply(s, depth)) {
        return Cow::Owned(out);
    }
    // Hata zinciri: "neyin olmadığı: nedeni".
    if let Some((what, why)) = s.split_once(": ") {
        let (a, c) = (lookup(what, depth + 1), lookup(why, depth + 1));
        if a != what || c != why {
            return Cow::Owned(format!("{a}: {c}"));
        }
    }
    Cow::Borrowed(s)
}

/// Başında bu olan metin kullanıcının yazdığıdır, çevrilmez.
pub const RAW: char = '\u{2}';

/// Metnin arayüz dilindeki karşılığı; sözlükte yoksa kendisi.
pub fn t(s: &str) -> Cow<'_, str> {
    if let Some(s) = s.strip_prefix(RAW) {
        return Cow::Borrowed(s);
    }
    if english() { lookup(s, 0) } else { Cow::Borrowed(s) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_names_patterns_and_chains() {
        let en = |s: &str| lookup(s, 0).into_owned();
        assert_eq!(en("Bağlan"), "Connect");
        assert_eq!(en("İndirildi: /a/Ses: 1"), "Downloaded: /a/Ses: 1");
        assert_eq!(en("Dosya alınamadı: aktarım iptal edildi"), "Couldn't receive the file: transfer cancelled");
        assert_eq!(en("bilinmeyen bir şey"), "bilinmeyen bir şey");
        assert!(is_english("en-US") && !is_english("tr_TR.UTF-8"));
    }

    /// Bozuk satır (eksik çeviri) bütün sözlüğü kaydırırdı.
    #[test]
    fn the_dictionary_is_well_formed() {
        let text = include_str!("../assets/en.txt");
        let blocks: Vec<Vec<&str>> = text
            .split("\n\n")
            .map(|b| b.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect())
            .filter(|b: &Vec<&str>| !b.is_empty())
            .collect();
        let mut seen = std::collections::HashSet::new();
        for b in blocks {
            assert_eq!(b.len(), 2, "çeviri satırı eksik ya da fazla: {b:?}");
            assert!(seen.insert(b[0]), "iki kez geçiyor: {}", b[0]);
            assert_eq!(b[0].matches('{').count(), b[1].matches('{').count(), "yer sayısı farklı: {}", b[0]);
        }
    }
}
