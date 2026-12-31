"""Sayfaların İngilizcesini Türkçesinden üretir. Sözlük `site/en.txt`: Türkçe satır, altında İngilizcesi.

Parçalar etiketlerin arasındaki metinlerdir; cümle içindeki bağlantı ve kodlar parçanın içinde
özniteliksiz durur (`<a>…</a>`) ve aynı sırayla geri konur.
"""
import pathlib
import re

LETTER = re.compile(r"[^\W\d_]")
ATTR = re.compile(r'((?:alt|aria-label|title|placeholder)=")([^"]*)(")')
META = re.compile(r'(<meta (?:name="description"|property="og:(?:title|description|image:alt)") content=")([^"]*)(")')


class Sozluk:
    def __init__(self, path):
        lines = [x for x in pathlib.Path(path).read_text().split("\n") if x and not x.startswith("#")]
        assert len(lines) % 2 == 0, "site/en.txt: çevirisi eksik satır var"
        self.book = dict(zip(lines[::2], lines[1::2]))
        self.used, self.missing = set(), []

    def word(self, s):
        if not LETTER.search(re.sub(r"@[A-Z][A-Z-]*@|<[^>]*>|\x01\d+\x01", "", s)):
            return s
        if s not in self.book:
            self.missing.append(s)
            return s
        self.used.add(s)
        return self.book[s]

    def part(self, s):
        """Etiketler arasındaki parça; baştaki ve sondaki boşluk, simge ve eşi dışarıda kalan etiket korunur."""
        lead, tail = "", ""
        while True:
            m = re.match(rf"\s+|\x01\d+\x01|</(?:a|code|b)>|<(a|code|b)\b[^>]*>", s)
            if not m or (m[1] and f"</{m[1]}>" in s):
                break
            lead, s = lead + m[0], s[m.end():]
        while True:
            m = re.search(r"(?:\s+|\x01\d+\x01|</(a|code|b)>|<(?:a|code|b)\b[^>]*>)$", s)
            if not m or (m[1] and re.search(rf"<{m[1]}\b", s)):
                break
            tail, s = m[0] + tail, s[:m.start()]
        if not s:
            return lead + tail
        outside = re.sub(r"<(a|code|b)\b[^>]*>.*?</\1>", "", s, flags=re.S)
        if "<" in s and not LETTER.search(re.sub(r"\x01\d+\x01", "", outside)):
            # Yalnızca yan yana bağlantılar: her birinin yazısı ayrı parçadır.
            return lead + re.sub(r"(<(a|code|b)\b[^>]*>)(.*?)(</\2>)", lambda m: m[1] + (m[3] if m[2] == "code" else self.part(m[3])) + m[4], s, flags=re.S) + tail
        tags = re.findall(r"<[a-z][^>]*>", s)
        out = self.word(re.sub(r"<([a-z]+)[^>]*>", r"<\1>", s))
        assert len(re.findall(r"<[a-z]+[^>]*>", out)) == len(tags), f"etiket sayısı farklı: {out}"
        if out != s:
            it = iter(tags)
            out = re.sub(r"<[a-z]+[^>]*>", lambda m: next(it), out)
        return lead + out + tail

    def page(self, s):
        head, body = s.split("<body>", 1)
        head = META.sub(lambda m: m[1] + self.word(m[2]) + m[3], head)
        head = re.sub(r"(<title>)(.*?)(</title>)", lambda m: m[1] + self.word(m[2]) + m[3], head)
        head = re.sub(r'<meta name="claude:search".*?>\n', "", head)
        head = head.replace('<html lang="tr">', '<html lang="en">').replace('content="tr_TR"', 'content="en_US"')
        icons = []

        def hide(m):
            icons.append(m[0])
            return f"\x01{len(icons) - 1}\x01"

        body = re.sub(r"<svg\b.*?</svg>", hide, body, flags=re.S)
        body = ATTR.sub(lambda m: m[1] + self.word(m[2]) + m[3], body)
        body = "".join(p if i % 2 else self.part(p) for i, p in enumerate(re.split(rf"(<(?!/?(?:a|code|b)\b)[^>]*>)", body)))
        return head + "<body>" + re.sub(r"\x01(\d+)\x01", lambda m: icons[int(m[1])], body)

    def check(self):
        assert not self.missing, "site/en.txt içinde yok:\n" + "\n".join(dict.fromkeys(self.missing))
        extra = set(self.book) - self.used
        assert not extra, "site/en.txt içinde artık kullanılmıyor:\n" + "\n".join(extra)
