//! Sorun bildirimi: tanı bilgilerini kişisel bilgileri ayıklayarak toplar.
use std::path::PathBuf;
use std::sync::Mutex;

pub const ISSUES: &str = "https://github.com/utkuince07/RivaDesk/issues/new";
/// Bağlantıyla taşınacak en uzun metin; daha uzunu tarayıcılar ve GitHub reddeder.
const MAX_LINK: usize = 5500;

/// Kimlik, IP adresi, dosya yolu, e-posta ve `names` içindeki adları gizler.
pub fn redact(text: &str, names: &[String]) -> String {
    let mut text = text.to_string();
    let mut names: Vec<&String> = names.iter().filter(|n| n.chars().count() > 1).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        text = text.replace(n.as_str(), "<ad>");
    }
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

fn line(l: &str) -> String {
    // Yol, içinde boşluk olabileceğinden satır sonuna kadar gizlenir.
    let start = |i: usize| i == 0 || l[..i].ends_with([' ', '"', '\'', '(', ':']);
    let bytes = l.as_bytes();
    let path = (0..l.len()).filter(|i| l.is_char_boundary(*i)).find(|&i| {
        start(i)
            && (l[i..].starts_with('/') && l[i + 1..].starts_with(|c: char| c.is_alphanumeric() || c == '.')
                || l[i..].starts_with("~/")
                || l[i..].starts_with("\\\\")
                || (bytes[i].is_ascii_alphabetic() && bytes.get(i + 1) == Some(&b':') && matches!(bytes.get(i + 2), Some(b'\\' | b'/'))))
    });
    let (l, tail) = match path {
        Some(i) => (&l[..i], "<yol>"),
        None => (l, ""),
    };
    let mut out: Vec<String> = vec![];
    // "123 456 789" biçimindeki kimlik de yakalansın.
    let mut digits: Vec<String> = vec![];
    let flush = |digits: &mut Vec<String>, out: &mut Vec<String>| {
        if digits.len() >= 3 { out.push("<kimlik>".into()) } else { out.append(digits) }
        digits.clear();
    };
    for w in l.split(' ') {
        let core = w.trim_matches(|c: char| !c.is_alphanumeric());
        if core.len() == 3 && core.bytes().all(|b| b.is_ascii_digit()) {
            digits.push(w.into());
            continue;
        }
        flush(&mut digits, &mut out);
        out.push(word(w));
    }
    flush(&mut digits, &mut out);
    out.join(" ") + tail
}

fn word(w: &str) -> String {
    let core = w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '[' && c != ']' && c != ':');
    let host = core.trim_start_matches('[').split(']').next().unwrap_or(core).trim_end_matches(':');
    let v4 = core.split(['/', ':']).next().unwrap_or(core);
    let hidden = if v4.parse::<std::net::Ipv4Addr>().is_ok() {
        "<ip>"
    } else if host.matches(':').count() > 1 && host.parse::<std::net::Ipv6Addr>().is_ok() {
        "<ip>"
    } else if core.len() >= 8 && core.bytes().all(|b| b.is_ascii_digit()) {
        "<kimlik>"
    } else if core.len() >= 32 && core.bytes().all(|b| b.is_ascii_hexdigit()) {
        "<anahtar>"
    } else if core.contains('@') && core.contains('.') {
        "<e-posta>"
    } else {
        return w.into();
    };
    w.replacen(core, hidden, 1)
}

/// GitHub'da doldurulmuş hâlde açılan sorun sayfası.
pub fn link(title: &str, body: &str) -> String {
    let encode = |s: &str| {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
                _ => out += &format!("%{b:02X}"),
            }
        }
        out
    };
    let mut body = body.to_string();
    while encode(&body).len() > MAX_LINK {
        body.pop();
    }
    format!("{ISSUES}?title={}&body={}", encode(title), encode(&body))
}

static CRASH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Program çökerse nedenini bu dosyaya yazar.
pub fn keep_crashes(path: Option<PathBuf>) {
    *CRASH.lock().unwrap() = path;
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(p) = CRASH.try_lock() {
            if let Some(p) = &*p {
                let text = format!("Riva Desk {}\n{info}\n", env!("CARGO_PKG_VERSION"));
                let _ = crate::files::write_private(p, text.as_bytes());
            }
        }
        old(info);
    }));
}

/// Son bir hafta içindeki çökmenin nedeni.
pub fn last_crash() -> Option<String> {
    let p = CRASH.lock().unwrap().clone()?;
    let age = std::fs::metadata(&p).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    if age.as_secs() > 7 * 86400 {
        return None;
    }
    let text = std::fs::read_to_string(p).ok()?;
    Some(text.chars().take(1200).collect())
}

/// Bildirimin gövdesi: kullanıcı üste ne olduğunu yazar, altta tanı bilgileri durur.
pub fn body(lines: &[(&str, String)], names: &[String]) -> String {
    let mut out = String::new();
    for (k, v) in lines.iter().filter(|l| !l.1.trim().is_empty()) {
        let sep = if v.contains('\n') { "\n" } else { " " };
        out += &format!("{k}:{sep}{}\n", redact(v.trim(), names));
    }
    out.trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_personal_is_left() {
        let names = ["Ayşe PC".to_string()];
        for (from, to) in [
            ("Ayşe PC bağlandı", "<ad> bağlandı"),
            ("123 456 789 yanıt vermiyor", "<kimlik> yanıt vermiyor"),
            ("kimlik 123456789.", "kimlik <kimlik>."),
            ("192.168.1.20:7419 reddetti", "<ip> reddetti"),
            ("[fe80::1]:7419 ve 2001:db8::2", "<ip> ve <ip>"),
            ("Kaydedilemedi: /home/ayşe/Gizli Belge.pdf", "Kaydedilemedi: <yol>"),
            (r"okunamadı: C:\Users\Ayşe\a.txt", "okunamadı: <yol>"),
            ("a@b.com yazdı", "<e-posta> yazdı"),
            ("60 kare/sn, hata 404", "60 kare/sn, hata 404"),
        ] {
            assert_eq!(redact(from, &names), to, "{from}");
        }
    }

    #[test]
    fn links_stay_short_enough() {
        let l = link("a b", &"ğ".repeat(5000));
        assert!(l.len() < 6000 && l.starts_with("https://github.com/") && l.contains("a%20b"), "{}", l.len());
    }
}
