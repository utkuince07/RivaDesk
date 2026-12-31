#!/usr/bin/env python3
"""Siteyi yayına hazırlar: yayin/ (sayfalar, varlıklar ve indirme dosyaları).

Sürüm, dosya boyutu ve SHA-256 özetleri dagitim/ içindeki gerçek dosyalardan yazılır.
Yeni sürümde notları `site/surumler.json` başına ekleyip bu betiği yeniden çalıştırmak yeter;
kurulu uygulamalar güncellemeyi yayımlanan `surum.json` dosyasından öğrenir.
"""
import hashlib
import html
import json
import pathlib
import re
import shutil

import ingilizce

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT, DIST = ROOT / "yayin", ROOT / "dagitim"
V = re.search(r'^version = "(.+?)"', (ROOT / "Cargo.toml").read_text(), re.M).group(1)
FILES = {
    "WIN": "RivaDesk-Windows.zip", "MAC": "RivaDesk-macOS.zip", "APK": "RivaDesk.apk",
    "LIN": "RivaDesk-Linux.AppImage",
}
UPDATE = {"WIN": "windows", "MAC": "macos", "APK": "android", "LIN": "linux"}
NEWS = json.loads((ROOT / "site/surumler.json").read_text())
assert NEWS[0]["surum"] == V, "site/surumler.json içine bu sürümün notlarını ekleyin"

if OUT.exists():
    shutil.rmtree(OUT)
shutil.copytree(ROOT / "site/varlik", OUT / "varlik")
(OUT / "indir").mkdir()

values = {"SURUM": V, "I-WIN": "\ue692", "I-MAC": "\ue516", "I-LIN": "\ueb02", "I-AND": "\ue008"}
rows, packages = [], {}
for key, name in FILES.items():
    data = (DIST / name).read_bytes()
    (OUT / "indir" / name).write_bytes(data)
    values |= {key: f"indir/{name}", f"{key}-AD": name,
               f"{key}-MB": f"{len(data) / 1e6:.1f} MB".replace(".", ",")}
    digest = hashlib.sha256(data).hexdigest()
    rows.append(f"<tr><td>{name}</td><td><code>{digest}</code></td></tr>")
    packages[UPDATE[key]] = {"yol": f"indir/{name}", "boyut": len(data), "sha256": digest}
# Uygulamaların güncelleme denetimi bunu okur (src/update.rs).
(OUT / "surum.json").write_text(json.dumps({"dosyalar": packages, "surumler": NEWS}, ensure_ascii=False, indent=1))
values["OZET"] = "".join(rows)
AYLAR = "Ocak Şubat Mart Nisan Mayıs Haziran Temmuz Ağustos Eylül Ekim Kasım Aralık".split()


MONTHS = "January February March April May June July August September October November December".split()


def tarih(t, months=AYLAR):
    y, a, g = t.split("-")
    return f"{int(g)} {months[int(a) - 1]} {y}"


def yeniler(key, months):
    return "".join(
        f'<li><div><b>{n["surum"]}</b><time datetime="{n["tarih"]}">{tarih(n["tarih"], months)}</time></div><ul>'
        + "".join(f"<li>{html.escape(x)}</li>" for x in n[key]) + "</ul></li>"
        for n in NEWS[:3]
    )


# Ana sayfada son üç sürüm; daha eskisi uygulamanın kendi listesinde durur.
values["YENI"] = yeniler("notlar", AYLAR)
values["WIN-SAYI"] = values["WIN-MB"].removesuffix(" MB")
english = {k: v.replace(",", ".") if k.endswith(("-MB", "-SAYI")) else v for k, v in values.items()}
english["YENI"] = yeniler("notlar_en", MONTHS)

SITE = "https://rivadesk.vercel.app/"
dil = ingilizce.Sozluk(ROOT / "site/en.txt")
(OUT / "en").mkdir()
for page in ("index.html", "yardim.html", "baglan.html"):
    page_html = (ROOT / "site" / page).read_text()
    for part, name in (("@UST@", "ust"), ("@ALT@", "alt")):
        page_html = page_html.replace(part, (ROOT / f"site/parca/{name}.html").read_text())
    url = "" if page == "index.html" else page
    link = f'<link rel="canonical" href="{SITE}{url}">'
    assert link in page_html, page
    page_html = page_html.replace(link, link + "".join(
        f'\n<link rel="alternate" hreflang="{k}" href="{SITE}{u}{url}">' for k, u in (("tr", ""), ("en", "en/"), ("x-default", ""))))
    ana = "" if page == "index.html" else "index.html"

    def yaz(text, known, to):
        to.write_text(re.sub(r"@([A-Z][A-Z-]*)@", lambda m: known[m[1]], text))

    yaz(page_html, values | {"ANA": ana, "DIL-YOL": f"en/{page}", "DIL-KOD": "en", "DIL-AD": "English", "DIL-KISA": "EN"}, OUT / page)
    text = dil.page(page_html)
    # Bir alt klasörde durur; varlıklar ve indirmeler ortaktır.
    text = re.sub(r'((?:href|src)=")(varlik/|@(?:WIN|MAC|APK|LIN)@")', r"\1../\2", text)
    # İngilizce ekran görüntüsü olanlar.
    for f in (ROOT / "site/varlik").glob("*-en.webp"):
        text = text.replace(f"varlik/{f.name.replace('-en', '')}", f"varlik/{f.name}")
    text = text.replace(link, link.replace(SITE, SITE + "en/")).replace(f'og:url" content="{SITE}', f'og:url" content="{SITE}en/')
    yaz(text, english | {"ANA": ana, "DIL-YOL": f"../{page}", "DIL-KOD": "tr", "DIL-AD": "Türkçe", "DIL-KISA": "TR"}, OUT / "en" / page)
dil.check()
kur = (ROOT / "site/kur.sh").read_text()
for key, arch in (("@OZET-X86@", "x86_64"), ("@OZET-ARM@", "aarch64")):
    name = f"rivadesk-aktarici-{arch}"
    data = (DIST / name).read_bytes()
    (OUT / "indir" / name).write_bytes(data)
    kur = kur.replace(key, hashlib.sha256(data).hexdigest())
(OUT / "kur.sh").write_text(kur)
print(f"{OUT} hazır, sürüm {V}")
