#!/usr/bin/env python3
"""Koddaki Türkçe metinlerden `assets/en.txt` içinde karşılığı olmayanları listeler."""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
book = set()
for block in (ROOT / "assets/en.txt").read_text().split("\n\n"):
    lines = [l for l in block.splitlines() if l and not l.startswith("#")]
    if lines:
        book.add(lines[0].replace("{!}", "{}"))
STR = re.compile(r'"((?:[^"\\]|\\.)*)"' + r"|'((?:[^'\\\n]|\\.)*)'|`((?:[^`\\]|\\.)*)`", re.S)


def strings(path):
    s = path.read_text()
    if path.suffix == ".rs":
        s = s.split("#[cfg(test)]\nmod tests")[0]
        s = re.sub(r"'(\\.|[^'\\])'", "' '", s)
    # Dizelerin içindeki // ve /* yorum değildir.
    s = re.sub(r'("(?:[^"\\]|\\.)*")|//[^\n]*|/\*.*?\*/', lambda m: m[1] or "", s, flags=re.S)
    # Kayıt dosyasına ya da konsola yazılanlar çevrilmez.
    s = re.sub(r"(eprintln|println|panic|expect|unreachable|debug_assert)!?\((?:[^()]|\([^()]*\))*\)", "", s)
    if path.suffix == ".java":
        # "a " + b + " c" tek metindir: aradaki değer yer tutucu olur.
        s = re.sub(r'"\s*\+\s*"', "", s)
        val = r"[\w.]+(?:\((?:[^()\"]|\([^()\"]*\))*\))?(?:\s/\s\d+)*"
        s = re.sub(rf'"\s*\+\s*(?:{val}|\([^()\"]*\))\s*\+\s*"', "{}", s)
        s = re.sub(rf'(?<![\w.)"])(?<!\+ )({val})\s*\+\s*"(?!\\n)', '"{}', s)
        s = re.sub(rf'(?<!\\n)"\s*\+\s*{val}(?!\s*\+)', '{}"', s)
    pat = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S) if path.suffix in (".rs", ".java") else STR
    for m in pat.finditer(s):
        t = next(g for g in m.groups() if g is not None)
        t = re.sub(r"\\\n\s*", "", t).replace('\\"', '"').replace("\n", "\\n")
        t = re.sub(r"\$\{(?:[^{}]|\{[^{}]*\})*\}", "{}", t) if path.suffix == ".js" else re.sub(r"\{[A-Za-z_0-9.]*(:[^{}]*)?\}", "{}", t)
        yield t


# Adlar, komutlar, dosyalar: çevrilecek bir şey yok.
SKIP = re.compile(
    r"^(Riva ?Desk|UzakMasa|uzakmasa .*|Old[A-Z]\w*|Content-Type|[\w -]+\.(ttf|apk|exe|app|lnk|plist)|Segoe UI|\w*[a-z][A-Z]\w*"
    r"|--.*|<\?xml.*|\?>.*|>\\n.*|\[Desktop.*|tell application.*|display notification.*|shut down|Exec=.*|Privacy_\w+|/d /c .*"
    r"|Software\\.*|Library/.*|WinSta0|Wayland|Windows|Linux|Video|Capture|Screen|Downloads?|Pictures|Documents|Publisher|English|Türkçe"
    r"|Download/.*|Edge|Opera|Firefox|Chrome|Safari|Full HD|(Alt|Ctrl) \+.*|Windows / Super|Ctrl|Alt|Shift|Esc|Tab|Win|Del|Home|End|Ins"
    r"|Balanced|Fast|Left|Middle|Right|Back|Forward|Enter|Backspace|Escape|Insert|Delete|Down|deprecation|Riva Desk \{\}( \{\})?(\.png|\\n.*)?"
    r"|Connecting…|Browser|Bağlantı bölümü yüklenemedi.*|The connection part.*|doğrudan|aktarıcı|<svg.*|Download .*|VideoDecoder.*|Son hata|Son olaylar|Çökme kaydı|Çizici|Riva Desk ağı|IP ile bağlantı|Görüntü|\{\}, sınır .*|, quoted.*|Pictures/.*"
    r"| bağlı| bağlanmak istiyor|Ekran |ara kareyle başladı|çözücü yanıt vermiyor|\{\} [-|] Riva Desk|Android \{\}.*|RIVADESK_\w+)$"
)

missing = {}
files = [*ROOT.glob("src/**/*.rs"), *ROOT.glob("web/src/*.rs"), *ROOT.glob("android/java/**/*.java"),
         ROOT / "site/varlik/baglan.js"]
for f in files:
    if f.name in ("dil.rs", "record.rs") or "relay.rs" == f.name:
        continue
    for t in strings(f):
        if t not in book and not SKIP.match(t) and re.search("[ğüşıöçĞÜŞİÖÇ]|[a-zA-Z]{3,} [a-zA-Z]{3,}|^[A-Z][a-z]{2,}", t):
            missing.setdefault(t, f.relative_to(ROOT))
for t, f in missing.items():
    print(f"{f}\t{t}")
sys.exit(bool(missing))
