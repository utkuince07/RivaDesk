// Tarayıcıdan bağlanma: arayüz, görüntünün çözülmesi, fare/klavye/dokunma. Ağ ve şifreleme
// uygulamayla ortak Rust kodudur (web/), burada cekirdek.js olarak yüklenir.
const $ = id => document.getElementById(id);
const form = $('form'), stage = $('sahne'), canvas = $('tuval'), box = $('yazi');
const ctx = canvas.getContext('2d', { alpha: false });
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
const NONE = { command: false, ctrl: false, alt: false, shift: false };

// iroh, aktarıcı adreslerini sonunda noktayla yazar ("iroh.link."). Kimi ara sunucu ve virüs koruyucu
// bunu çözemeyip bağlantıyı keser; noktasızı aynı sunucudur.
const plain = u => String(u).replace(/^(\w+:\/\/[^/:]+)\.(?=[/:])/, '$1');
const Socket = WebSocket, get = fetch;
globalThis.WebSocket = class extends Socket { constructor(u, p) { super(plain(u), p); } };
globalThis.fetch = (r, o) => r instanceof Request
  ? get(plain(r.url) === r.url ? r : new Request(plain(r.url), r), o) : get(plain(r), o);

// Metinler Türkçedir; İngilizce sayfada çekirdekteki sözlükle, gösterilirken çevrilir.
const en = document.documentElement.lang === 'en';
let words = null;
const EARLY = {
  'Bağlanılıyor…': 'Connecting…',
  'Bağlantı bölümü yüklenemedi. Sayfayı yenileyin, olmazsa tarayıcınızı güncelleyin.': "The connection part couldn't be loaded. Reload the page; if that doesn't help, update your browser.",
};
const t = x => !en ? x : EARLY[x] ?? words?.(x) ?? x;

let core; // bir kez yüklenir
const load = () => core ??= import('./cekirdek.js').then(async m => { await m.default(); words = m.english; return m; })
  .catch(e => { core = null; throw e; });

/** Süren oturum; yoksa null. */
let s = null;

const send = m => { try { s?.link?.send(JSON.stringify(m)); } catch (e) { console.warn(e); } };
const input = m => send({ Input: m });
const tap = (key, mods = {}) => input({ Tap: { key, mods: { ...NONE, ...mods } } });

// ---- Bağlanma ----

const device = () => {
  const u = navigator.userAgent;
  const b = /Edg\//.test(u) ? 'Edge' : /OPR\//.test(u) ? 'Opera' : /Firefox\//.test(u) ? 'Firefox' : /Chrome\//.test(u) ? 'Chrome' : /Safari\//.test(u) ? 'Safari' : 'Tarayıcı';
  return `${en ? 'Browser' : 'Tarayıcı'} (${b})`;
};

async function videoWorks() {
  try {
    return (await VideoDecoder.isConfigSupported({ codec: 'vp09.00.10.08' })).supported === true;
  } catch { return false; }
}

async function lookup(id) {
  for (let i = 0; ; i++) {
    const r = await fetch(`/api/kimlik?id=${id}`).catch(() => null);
    if (r?.ok) return (await r.json()).node;
    // Vercel'in saldırı koruması ara sıra tek bir isteği geri çevirir.
    if (i === 3) throw Error(r ? 'Kimlik hizmeti şu an yanıt vermiyor, biraz sonra yeniden deneyin' : 'Kimlik hizmetine ulaşılamadı, internet bağlantınızı kontrol edin');
    await new Promise(f => setTimeout(f, 500 << i));
  }
}

const idBox = $('kimlik');
idBox.oninput = () => {
  const d = idBox.value.replace(/\D/g, '').slice(0, 9);
  if (idBox.selectionStart === idBox.value.length) idBox.value = d.replace(/(\d{3})(?=\d)/g, '$1 ');
};

// Düğme bu betik hazır olana kadar kapalıdır: yoksa tarayıcı formu kendisi göndermeye kalkar.
form.querySelector('button').disabled = false;
form.onsubmit = async e => {
  e.preventDefault();
  const id = idBox.value.replace(/\D/g, ''), password = $('parola').value.trim();
  $('hata').textContent = '';
  if (en) await load().catch(() => {});
  if (!/^[1-9]\d{8}$/.test(id)) { fail('Kimlik 9 haneli olmalı'); idBox.focus(); return; }
  const me = s = {
    id, password, resume: new Uint8Array(), attempt: 0, level: 0, info: null, w: 0, h: 0,
    queue: Promise.resolve(), frames: 0, bytes: 0, latency: 0, zoom: 1, px: 0, py: 0,
  };
  $('oturum').hidden = false;
  progress();
  document.documentElement.classList.add('bagli');
  busy('Bağlanılıyor…');
  $('satirlar').replaceChildren();
  try {
    const [m, node, video] = await Promise.all([load(), lookup(id), videoWorks()]);
    if (s !== me) return;
    Object.assign(me, { Link: m.Link, node, video });
    open(me);
  } catch (e) {
    if (s === me) leave(e instanceof WebAssembly.CompileError || e instanceof TypeError
      ? 'Bağlantı bölümü yüklenemedi. Sayfayı yenileyin, olmazsa tarayıcınızı güncelleyin.' : e.message);
  }
};

function open(me) {
  me.direct = false;
  sizes();
  const link = me.link = new me.Link(me.node, me.password, device(), me.video, me.resume, (what, ...a) => {
    // Kapatılmış oturumun gecikmiş haberi.
    if (s === me && me.link === link) on[what]?.(me, ...a);
  });
}

// ---- Doğrudan yol (WebRTC) ----
// Oturum aktarıcıdan başlar. Arada doğrudan yol kurulursa oturum oraya taşınır, kurulmazsa olduğu yerde sürer.

const STUN = [{ urls: ['stun:stun.cloudflare.com:3478', 'stun:stun.l.google.com:19302'] }];

async function direct(me) {
  // Doğrudan yol hep kopuyorsa aktarıcıda kal.
  if (me.direct || me.pc || me.fails >= 2 || !globalThis.RTCPeerConnection) return;
  const pc = me.pc = new RTCPeerConnection({ iceServers: STUN });
  const drop = () => { if (me.pc === pc && !me.direct) { me.pc = null; pc.close(); } };
  const ch = pc.createDataChannel('riva');
  ch.binaryType = 'arraybuffer';
  ch.onopen = () => { if (s === me && me.pc === pc) shift(me, pc, ch); else pc.close(); };
  pc.onconnectionstatechange = () => { if (pc.connectionState === 'failed') drop(); };
  setTimeout(drop, 25000);
  try {
    const all = new Promise(ok => { pc.onicegatheringstatechange = () => pc.iceGatheringState === 'complete' && ok(); });
    await pc.setLocalDescription();
    await Promise.race([all, new Promise(ok => setTimeout(ok, 1500))]);
    if (me.pc === pc) send({ Rtc: pc.localDescription.sdp });
  } catch (e) { console.warn(e); drop(); }
}

/** Kanal açıldı: aynı oturum buradan sürdürülür. Yenisi kabul edilene kadar eskisi çalışır. */
async function shift(me, pc, ch) {
  while (me.putting || me.get) await new Promise(ok => setTimeout(ok, 300)); // dosya yarım kalmasın
  if (s !== me || me.pc !== pc || !me.link || ch.readyState !== 'open') return;
  const old = me.link;
  const link = me.Link.direct(ch, me.password, device(), me.video, me.resume, (what, ...a) => {
    if (s !== me) return;
    if (me.link === link) { me.quiet = 0; return on[what]?.(me, ...a); }
    if (me.link !== old) return;
    if (what === 'end') { me.pc = null; pc.close(); link.free(); me.fails = 2; }
    if (what !== 'accepted') return;
    release();
    Object.assign(me, { link, direct: true, since: Date.now(), quiet: 0 });
    old.free();
    me.queue = me.queue.then(() => { me.decoder?.reset(); me.decoder = null; });
    sizes();
    on.accepted(me, ...a);
  });
}

function busy(text) {
  $('durum').textContent = t(text ?? '');
  $('bekle').hidden = !text;
}
const fail = x => { $('hata').textContent = t(x); lastError = x || lastError; };
let lastError = '';

function leave(why = '') {
  const old = s;
  s = null;
  clearTimeout(old?.timer);
  old?.decoder?.reset();
  old?.audio?.close();
  old?.link?.free();
  // Veda mesajı gitsin diye hemen kapatılmaz.
  if (old?.pc) setTimeout(() => old.pc.close(), 500);
  $('oturum').hidden = true;
  $('konus').hidden = $('dosyalar').hidden = true;
  $('dosya').ariaExpanded = 'false';
  pen(false);
  $('sohbet').ariaExpanded = $('ses').ariaPressed = 'false';
  document.documentElement.classList.remove('bagli');
  document.title = t('Tarayıcıdan bağlan | Riva Desk');
  if (document.fullscreenElement) document.exitFullscreen();
  canvas.width = canvas.height = 1;
  fail(why);
}
$('kapat').onclick = $('vazgec').onclick = () => leave();
// Karşı taraf koptuğunu hemen anlasın, yarım dakika meşgul görünmesin.
addEventListener('pagehide', () => { if (s) leave(); });
// Yanlışlıkla sekme kapatmaya karşı.
addEventListener('beforeunload', e => { if (s?.info) e.preventDefault(); });

// ---- Karşı taraftan gelenler ----

const on = {
  waiting: () => busy('Karşı tarafın onayı bekleniyor…'),
  accepted(me, json, key) {
    me.info = JSON.parse(json);
    me.resume = key;
    me.attempt = 0;
    me.level = 0;
    const { name, monitors, os } = me.info;
    $('ad').textContent = name;
    document.title = `${name} | Riva Desk`;
    $('telefon').hidden = os !== 'android';
    $('kalem').hidden = $('karart').hidden = true;
    const m = $('ekranlar'), at = me.monitor ?? 0;
    m.replaceChildren(...monitors.map((m, i) => new Option(t(m), i, false, i === at)));
    m.hidden = monitors.length < 2;
    if (!me.direct) busy('Görüntü bekleniyor…');
    const q = $('kalite').value;
    if (q !== 'Balanced') send({ Quality: q });
    if (at) send({ Monitor: at });
    box.focus({ preventScroll: true });
  },
  features(me, json) {
    me.level = JSON.parse(json).version;
    send({ Limit: +$('boyut').value });
    if (me.sound) send({ Sound: true });
    $('kalem').hidden = me.level < 8;
    $('karart').hidden = me.level < 8 || me.info.os === 'android';
    if (me.level >= 7) direct(me);
  },
  rtc(me, sdp) { me.pc?.setRemoteDescription({ type: 'answer', sdp }).catch(e => console.warn(e)); },
  resize(me, w, h) {
    // Sıradaki kareler eski boyuttadır: değişim de sıraya girer.
    me.queue = me.queue.then(() => {
      if (s !== me || (me.w === w && me.h === h)) return;
      Object.assign(me, { w, h, renew: true });
      Object.assign(canvas, { width: w, height: h });
      fit();
    });
  },
  frame(me, n, rects, videos) {
    const size = videos.reduce((t, v) => t + v[0].length, 0) + rects.reduce((t, r) => t + r[4].length, 0);
    me.bytes += size;
    const link = me.link;
    me.queue = me.queue.then(async () => {
      for (const [data, areas] of videos) await film(me, data, areas);
      const shots = await Promise.all(rects.map(r => createImageBitmap(new Blob([r[4]], { type: 'image/jpeg' }))));
      if (s !== me || me.link !== link) return;
      shots.forEach((b, i) => { ctx.drawImage(b, rects[i][0], rects[i][1]); b.close(); });
      send({ Ack: n });
      me.frames++;
      if (!$('bekle').hidden) busy();
    }).catch(e => {
      if (s !== me || me.link !== link) return;
      console.warn(e);
      // Çözülemeyen video: aynı oturuma yalnızca JPEG isteyerek dönülür.
      me.video = false;
      me.decoder = null;
      on.end(me, 'Görüntü çözülemedi', true);
    });
  },
  clipboard(me, t) {
    me.clip = t;
    navigator.clipboard?.writeText(t).catch(() => {}); // sayfa odakta değilse izin verilmez
  },
  latency(me, ms) { me.latency = ms; },
  notice(me, x) {
    note(t(x));
    if (x.startsWith('Dosya kaydedildi') && !$('dosyalar').hidden) go(me.folder?.path ?? '');
  },
  blank(me, on) {
    $('karart').ariaPressed = on;
    $('karart').ariaLabel = $('karart').title = t(on ? 'Karşı ekranı geri aç' : 'Karşı ekranı karart');
  },
  listing(me, json) { show(me, JSON.parse(json)); },
  file(me, name, size) { me.get?.begin(name, size); },
  chunk(me, data) { me.get?.add(data); },
  fileEnd(me) { me.get?.end(); },
  getDone(me, why) { finish(me, why); },
  chat(me, text) {
    line(text, false);
    if ($('konus').hidden) note(`${me.info.name}: ${text}`);
  },
  sound(me, pcm) { play(me, pcm); },
  end(me, why, again) {
    lastError = why;
    if (!again || !me.resume.length) return leave(why);
    if (me.get) finish(me, 'Bağlantı koptu');
    on.blank(me, false);
    me.link.free();
    me.link = null;
    if (me.direct && Date.now() - me.since < 30000) me.fails = (me.fails ?? 0) + 1;
    me.pc?.close();
    me.pc = null;
    me.decoder?.reset();
    me.decoder = null;
    me.queue = Promise.resolve();
    me.attempt++;
    busy('Bağlantı koptu, yeniden bağlanılıyor…');
    me.timer = setTimeout(() => open(me), 1000 * Math.min(8, 1 << Math.min(me.attempt - 1, 3)));
  },
};

/** VP9 karesini çözüp yalnızca değişen bölgelerini çizer. */
async function film(me, data, areas) {
  const key = !(data[0] & 4);
  // Safari'nin çözücüsü boyut değişse de ilk boyutta kalır: yeni boyut yeni çözücüyle başlar.
  if (key && me.renew) { me.decoder?.close(); me.decoder = null; }
  if (key) me.renew = false;
  if (!me.decoder) {
    if (!key) throw Error('ara kareyle başladı');
    const d = me.decoder = new VideoDecoder({ output: f => me.got?.(f), error: e => me.lost?.(e) });
    // 0.9.2 ve öncesi renk aralığını videoda belirtmez.
    d.configure({ codec: 'vp09.00.10.08', optimizeForLatency: true, colorSpace: { primaries: 'bt709', transfer: 'bt709', matrix: 'bt709', fullRange: true } });
  }
  const frame = await new Promise((ok, bad) => {
    const t = setTimeout(() => bad(Error('çözücü yanıt vermiyor')), 5000);
    me.got = f => { clearTimeout(t); ok(f); };
    me.lost = e => { clearTimeout(t); bad(e); };
    me.decoder.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: me.stamp = (me.stamp ?? 0) + 1000, data }));
  });
  if (s === me) {
    // Her çizim bütün kareyi dönüştürür: bölgeler maske olur, kare bir kez çizilir.
    ctx.save();
    ctx.beginPath();
    for (let i = 0; i < areas.length; i += 4) ctx.rect(...areas.subarray(i, i + 4));
    ctx.clip();
    ctx.drawImage(frame, 0, 0);
    ctx.restore();
  }
  frame.close();
}

setInterval(() => {
  if (!s?.info) return;
  const rate = decimal((s.bytes * 8e-6).toFixed(1)), way = s.direct ? 'doğrudan' : 'aktarıcı';
  $('hiz').textContent = `${Math.round(s.latency)} ms · ` + (en
    ? `${s.frames} fps · ${rate} Mbit/s · ${s.direct ? 'direct' : 'relay'}`
    : `${s.frames} kare/sn · ${rate} Mbit/sn · ${way}`);
  s.frames = s.bytes = 0;
  // Karşı taraf en geç iki saniyede bir ses verir. Doğrudan yol sustuysa kopmuştur, aktarıcıya dönülür.
  if (s.direct && s.link && s.quiet++ >= 5) on.end(s, 'Doğrudan yol koptu', true);
}, 1000);

const decimal = x => en ? x : x.replace('.', ',');

function note(text) {
  const p = Object.assign(document.createElement('p'), { textContent: text });
  $('not').append(p);
  while ($('not').children.length > 3) $('not').firstChild.remove();
  setTimeout(() => p.remove(), 6000);
}

// ---- Görüntünün yeri ----

function fit() {
  if (!s?.w) return;
  const k = s.scale = Math.min(stage.clientWidth / s.w, stage.clientHeight / s.h) * s.zoom;
  const place = (pan, room, len) => len <= room ? (room - len) / 2 : Math.min(0, Math.max(room - len, pan));
  s.px = place(s.px, stage.clientWidth, s.w * k);
  s.py = place(s.py, stage.clientHeight, s.h * k);
  canvas.style.transform = `translate(${s.px}px,${s.py}px) scale(${k})`;
}
new ResizeObserver(fit).observe(stage);

function zoom(by, x, y) {
  const old = s.zoom, z = s.zoom = Math.min(6, Math.max(1, old * by));
  s.px = x - (x - s.px) * z / old;
  s.py = y - (y - s.py) * z / old;
  fit();
}

/** Sahnedeki nokta, 0..65535 aralığında. */
function spot(e) {
  const r = stage.getBoundingClientRect();
  const f = (v, len) => Math.round(Math.min(1, Math.max(0, v / len)) * 65535);
  return { x: f(e.clientX - r.left - s.px, s.w * s.scale), y: f(e.clientY - r.top - s.py, s.h * s.scale) };
}
let at = '';
function move(e) {
  const p = spot(e), k = `${p.x} ${p.y}`;
  if (k !== at) { at = k; input({ Move: p }); }
}

// ---- Fare ve dokunma ----

const BUTTONS = ['Left', 'Middle', 'Right', 'Back', 'Forward'];
const held = new Set();
const press = (button, down, mods = {}) => {
  if (down) held.add(button); else if (!held.delete(button)) return;
  input({ Button: { button, down, mods: { ...NONE, ...mods } } });
};
const click = b => { press(b, true); press(b, false); };
const release = () => [...held].forEach(b => press(b, false));
const mods = e => ({ command: mac ? e.metaKey : e.ctrlKey, ctrl: mac && e.ctrlKey, alt: e.altKey, shift: e.shiftKey });
const ready = () => s?.w && $('bekle').hidden;
const onScreen = e => e.target === canvas || e.target === stage;

/** Kalem açıkken fare ve tek parmak karşı ekranın üstüne çizer. */
let drawing = false, stroke = false, dots = [], begun = false;
function pen(on) {
  drawing = on;
  stroke = false;
  dots = [];
  stage.classList.toggle('ciz', on);
  $('kalem').ariaPressed = on;
  $('kalem').ariaLabel = $('kalem').title = t(on ? 'Çizimi bitir' : 'Karşı ekranın üstüne çiz');
}
function dot(e) {
  for (const c of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) { const p = spot(c); dots.push([p.x, p.y]); }
  if (dots.length === 1 || dots.length > 200) return ink();
  if (!dot.wait) dot.wait = requestAnimationFrame(() => { dot.wait = 0; ink(); });
}
function ink() {
  if (dots.length) send({ Draw: { begin: begun, points: dots.splice(0, 512) } });
  begun = false;
}
const startStroke = e => { ink(); stroke = begun = true; dot(e); };

/** Ekrandaki parmaklar ve o anki hareketin türü. */
const fingers = new Map();
let gesture = null;

stage.addEventListener('pointerdown', e => {
  if (!ready() || !onScreen(e)) return;
  e.preventDefault();
  stage.setPointerCapture(e.pointerId);
  if (e.pointerType !== 'touch') {
    box.focus({ preventScroll: true });
    if (drawing) { if (e.button === 0) startStroke(e); return; }
    move(e);
    if (BUTTONS[e.button]) press(BUTTONS[e.button], true, mods(e));
    return;
  }
  fingers.set(e.pointerId, e);
  if (fingers.size === 1 && drawing) {
    gesture = { kind: 'draw', start: e };
    startStroke(e);
  } else if (fingers.size === 1) {
    gesture = { kind: 'wait', start: e, timer: setTimeout(() => {
      if (gesture?.kind !== 'wait') return;
      gesture.kind = 'done';
      move(e);
      click('Right');
      navigator.vibrate?.(15);
    }, 500) };
  } else if (fingers.size === 2 && gesture) {
    clearTimeout(gesture.timer);
    release();
    stroke = false;
    gesture = { kind: 'two', ...pair(), rest: 0 };
    gesture.span0 = gesture.span;
  }
});

function pair() {
  const [a, b] = [...fingers.values()], r = stage.getBoundingClientRect();
  return { x: (a.clientX + b.clientX) / 2 - r.left, y: (a.clientY + b.clientY) / 2 - r.top,
    span: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) };
}

stage.addEventListener('pointermove', e => {
  if (!ready()) return;
  if (stroke && e.pointerType !== 'touch') return dot(e);
  if (drawing && e.pointerType !== 'touch') return;
  if (e.pointerType !== 'touch') { if (held.size || onScreen(e)) move(e); return; }
  if (!fingers.has(e.pointerId) || !gesture) return;
  fingers.set(e.pointerId, e);
  const g = gesture;
  if (g.kind === 'wait' && Math.hypot(e.clientX - g.start.clientX, e.clientY - g.start.clientY) > 10) {
    clearTimeout(g.timer);
    g.kind = 'drag';
    move(g.start);
    press('Left', true);
  }
  if (g.kind === 'draw') return dot(e);
  if (g.kind === 'drag') move(e);
  if (fingers.size !== 2) return;
  const p = pair();
  // Parmaklar açılıp kapanıyorsa büyütme, birlikte gidiyorsa kaydırma.
  if (g.kind === 'two') {
    if (Math.abs(p.span - g.span0) > 24) g.kind = 'zoom';
    else if (Math.abs(p.y - g.y) > 10) { g.kind = 'scroll'; move(g.start ?? e); }
    else return;
  } else if (g.kind === 'zoom') {
    s.px += p.x - g.x;
    s.py += p.y - g.y;
    zoom(p.span / g.span, p.x, p.y);
  } else if (g.kind === 'scroll') {
    g.rest += (p.y - g.y) / 24;
    const n = Math.trunc(g.rest);
    g.rest -= n;
    if (n) input({ Scroll: { dx: 0, dy: -n } });
  }
  Object.assign(g, p);
});

function lift(e) {
  if (stroke) { stroke = false; ink(); }
  if (e.pointerType !== 'touch') { if (BUTTONS[e.button]) press(BUTTONS[e.button], false); return; }
  if (!fingers.delete(e.pointerId) || !gesture) return;
  clearTimeout(gesture.timer);
  if (gesture.kind === 'wait' && e.type === 'pointerup' && ready()) { move(gesture.start); click('Left'); }
  if (gesture.kind === 'drag') release();
  gesture = fingers.size ? { kind: 'done' } : null;
}
stage.addEventListener('pointerup', lift);
stage.addEventListener('pointercancel', lift);
stage.addEventListener('contextmenu', e => { if (onScreen(e)) e.preventDefault(); });

let wheel = { x: 0, y: 0 };
stage.addEventListener('wheel', e => {
  if (!ready() || !onScreen(e)) return;
  e.preventDefault();
  const k = [1 / 40, 1, 10][e.deltaMode];
  wheel.x += e.deltaX * k;
  wheel.y += e.deltaY * k;
  const dx = Math.trunc(wheel.x), dy = Math.trunc(wheel.y);
  wheel.x -= dx;
  wheel.y -= dy;
  if (dx || dy) input({ Scroll: { dx, dy } });
}, { passive: false });

// ---- Klavye ----

const KEYS = { Enter: 'Enter', Tab: 'Tab', Backspace: 'Backspace', Escape: 'Escape', Insert: 'Insert', Delete: 'Delete',
  Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown',
  ArrowLeft: 'Left', ArrowRight: 'Right', ArrowUp: 'Up', ArrowDown: 'Down' };

box.addEventListener('keydown', e => {
  if (drawing && e.key === 'Escape') { e.preventDefault(); return pen(false); }
  if (!ready() || e.isComposing) return;
  const m = mods(e), text = [...e.key].length === 1;
  const chord = !e.getModifierState('AltGraph') && (m.command || m.ctrl || (m.alt && !mac));
  if (text && !chord) return; // yazı `input` olayıyla gelir
  // Yapıştırma: tarayıcı panoyu ancak kendi olayında okutur.
  if (text && m.command && !m.alt && !m.shift && e.key.toLowerCase() === 'v') return;
  const f = /^F(\d{1,2})$/.exec(e.key);
  const key = f ? { F: +f[1] } : text ? { Char: e.key.toLowerCase() } : KEYS[e.key];
  if (!key) return;
  e.preventDefault();
  tap(key, m);
});
box.addEventListener('input', e => {
  if (e.isComposing) return;
  flush();
  // Telefon klavyesinin silme tuşu `keydown` göndermeyebilir.
});
box.addEventListener('compositionend', () => flush());
box.addEventListener('beforeinput', e => {
  const k = { deleteContentBackward: 'Backspace', insertLineBreak: 'Enter', insertParagraph: 'Enter' }[e.inputType];
  if (k && !e.isComposing) { e.preventDefault(); if (ready()) tap(k); }
});
// Boş kutuda silme olayı doğmaz: hep bir harf durur.
const REST = '\u200b';
function flush() {
  const t = box.value.replaceAll(REST, '');
  box.value = REST;
  if (t && ready()) input({ Text: t });
}
box.value = REST;
box.addEventListener('paste', e => {
  e.preventDefault();
  const t = e.clipboardData.getData('text/plain');
  if (!ready() || !t) return;
  send({ Clipboard: t.replaceAll('\r\n', '\n') });
  tap({ Char: 'v' }, { command: true });
});
box.addEventListener('blur', () => { if (s) release(); });
addEventListener('blur', () => { if (s) release(); });

// ---- Araç çubuğu ----

const back = () => box.focus({ preventScroll: true });
$('klavye').onclick = back;
$('tam').onclick = () => {
  if (document.fullscreenElement) document.exitFullscreen();
  else $('oturum').requestFullscreen?.().then(() => navigator.keyboard?.lock?.().catch(() => {})).catch(() => {});
  back();
};
if (!document.fullscreenEnabled) $('tam').hidden = true;
$('telefon').onclick = e => {
  const b = e.target.closest('button');
  if (b && ready()) tap(b.dataset.k, { alt: 'alt' in b.dataset });
};

const store = (k, v) => { try { return v === undefined ? localStorage.getItem(k) : localStorage.setItem(k, v); } catch { return null; } };
/** Kullanıcı seçmediyse yola uygun değerler: ortak aktarıcı büyük görüntüye yetmez. */
function sizes() {
  for (const [id, key, slow, fast] of [['boyut', 'riva.boyut', '720', '1080'], ['kalite', 'riva.kalite', 'Fast', 'Balanced']]) {
    const el = $(id), usual = s?.direct ? fast : slow;
    el.value = store(key) ?? usual;
    if (el.selectedIndex < 0) el.value = usual;
  }
}
sizes();
const saveSize = () => store('riva.boyut', $('boyut').value), saveQuality = () => store('riva.kalite', $('kalite').value);
$('boyut').onchange = () => { saveSize(); send({ Limit: +$('boyut').value }); back(); };
$('kalite').onchange = () => { saveQuality(); send({ Quality: $('kalite').value }); back(); };
$('ekranlar').onchange = () => { s.monitor = +$('ekranlar').value; send({ Monitor: s.monitor }); back(); };

$('ses').onclick = () => {
  s.sound = !s.sound;
  $('ses').ariaPressed = s.sound;
  $('ses').ariaLabel = t(s.sound ? 'Sesi kapat' : 'Sesi aç');
  // Tarayıcı sesi ancak tıklamayla açtırır.
  if (s.sound) { s.audio ??= new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' }); s.audio.resume(); }
  send({ Sound: s.sound });
  back();
};
function play(me, pcm) {
  const a = me.audio;
  if (!me.sound || !a) return;
  const n = pcm.length / 2, b = a.createBuffer(2, n, 48000);
  for (let c = 0; c < 2; c++) {
    const to = b.getChannelData(c);
    for (let i = 0; i < n; i++) to[i] = pcm[i * 2 + c] / 32768;
  }
  // Kesintide küçük bir pay bırakılır; biriken ses atılır ki görüntüden geri kalmasın.
  if (!(me.next > a.currentTime)) me.next = a.currentTime + 0.06;
  if (me.next > a.currentTime + 0.5) return;
  const src = a.createBufferSource();
  src.buffer = b;
  src.connect(a.destination);
  src.start(me.next);
  me.next += n / 48000;
}

function line(t, mine) {
  const p = Object.assign(document.createElement('p'), { textContent: t, className: mine ? 'ben' : '' });
  $('satirlar').append(p);
  p.scrollIntoView({ block: 'end' });
}
$('sohbet').onclick = () => {
  const open = $('konus').hidden;
  $('konus').hidden = !open;
  if (open) files(false);
  $('sohbet').ariaExpanded = open;
  if (open) $('mesaj').focus(); else back();
};
$('soyle').onsubmit = e => {
  e.preventDefault();
  const text = $('mesaj').value.trim();
  if (!text) return;
  if (s.level < 4) { note(t('Karşı taraftaki Riva Desk eski, sohbet desteklemiyor.')); return; }
  send({ Chat: text });
  line(text, true);
  $('mesaj').value = '';
};

$('kalem').onclick = () => { pen(!drawing); back(); };
$('karart').onclick = () => { send({ Blank: $('karart').ariaPressed !== 'true' }); back(); };

// ---- Dosyalar ----

const size = n => {
  let u = 0;
  while (n >= 1000 && u < 4) { n /= 1000; u++; }
  return `${decimal(n.toFixed(u && n < 100 ? 1 : 0))} ${['B', 'KB', 'MB', 'GB', 'TB'][u]}`;
};
const icons = new URL('ikon.svg', import.meta.url).pathname;
function button(cls, icon, label, act) {
  const b = Object.assign(document.createElement('button'), { type: 'button', className: cls, onclick: act });
  b.innerHTML = `<svg class="ic" aria-hidden="true"><use href="${icons}#${icon}"/></svg>`;
  if (label) b.ariaLabel = b.title = label;
  return b;
}

const go = path => { send({ List: path }); $('dosyalar').ariaBusy = 'true'; };
function files(open) {
  $('dosyalar').hidden = !open;
  $('dosya').ariaExpanded = open;
  if (!open) return;
  $('konus').hidden = true;
  $('sohbet').ariaExpanded = 'false';
  go(s.folder?.path ?? '');
}
$('dosya').onclick = () => {
  if (!ready()) return;
  // Eski sürüm klasör göstermez, yalnızca dosya alır.
  if (s.level < 4) return $('sec').click();
  files($('dosyalar').hidden);
  if ($('dosyalar').hidden) back();
};
$('dkapat').onclick = () => { files(false); back(); };
$('ust').onclick = () => go(s.folder.parent);
$('bas').onclick = () => go('');
$('yenile').onclick = () => go(s.folder?.path ?? '');

const MOST = 2000;
function show(me, l) {
  $('dosyalar').ariaBusy = 'false';
  $('dhata').hidden = !l.error;
  $('dhata').textContent = t(l.error ?? '');
  // Açılamayan klasör için eskisi yerinde kalır.
  if (l.error && me.folder) return;
  me.folder = l;
  $('ust').disabled = l.parent == null;
  $('yol').textContent = l.path || t('Başlangıç yerleri');
  const rows = l.entries.slice(0, MOST).map(e => {
    const row = document.createElement('li'), name = l.path ? e.name : t(e.name);
    const main = button('ac', 'belge', '', () => e.dir ? go(e.path) : take(me, e));
    main.append(Object.assign(document.createElement('span'), { textContent: name }));
    if (!e.dir) main.append(Object.assign(document.createElement('small'), { textContent: size(e.size) }));
    if (e.dir) { row.className = 'klasor'; main.querySelector('use').setAttribute('href', `${icons}#klasor`); }
    row.append(main);
    if (l.path) row.append(button('', 'indir', en ? `Download ${name}` : `${name} indir`, () => take(me, e)));
    return row;
  });
  const info = l.entries.length > MOST ? t(`Yalnızca ilk ${MOST} öğe gösteriliyor`) : l.entries.length || l.error ? '' : t('Klasör boş.');
  if (info) rows.push(Object.assign(document.createElement('li'), { className: 'boskla', textContent: info }));
  $('liste').replaceChildren(...rows);
  $('liste').scrollTop = 0;
}

function progress(text = '', stop = false) {
  $('aktarim').textContent = text;
  $('iptal').hidden = !stop;
}
$('iptal').onclick = () => { if (s?.get) send('GetCancel'); };

const CRC = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
  return n;
});
// Zip'in ve tarayıcı belleğinin rahat taşıdığı sınır.
const LIMIT = 2e9;

/** Gelen dosyaları toplar. Klasör, sıkıştırmasız tek bir .zip olur. */
class Take {
  constructor(me, entry) { Object.assign(this, { me, entry, parts: [], fresh: [], held: 0, total: 0, files: [] }); }
  begin(name, size) {
    this.now = { name, size, crc: -1, at: this.total, got: 0 };
    if (this.entry.dir) this.push(new Uint8Array(30 + new TextEncoder().encode(name).length));
    this.now.head = this.fresh.length - 1;
    this.step(true);
    if (this.total + size > LIMIT) this.stop('Tarayıcıya en çok 2 GB indirilebilir, daha büyüğü için programı kullanın');
  }
  stop(why) { if (!this.why) { this.why = why; send('GetCancel'); } }
  push(b) { this.fresh.push(b); this.held += b.length; this.total += b.length; }
  add(b) {
    if (this.why || !this.now) return;
    if (this.entry.dir) {
      let c = this.now.crc;
      for (let i = 0; i < b.length; i++) c = CRC[(c ^ b[i]) & 255] ^ (c >>> 8);
      this.now.crc = c;
    }
    this.now.got += b.length;
    this.push(b);
    if (this.total > LIMIT) this.stop('Tarayıcıya en çok 2 GB indirilebilir, daha büyüğü için programı kullanın');
    this.step();
  }
  step(now) {
    const at = performance.now();
    if (!now && at - (this.last ?? 0) < 200) return;
    this.last = at;
    const { name, got, size: all } = this.now;
    progress(t(`Alınıyor: ${name}`) + (all ? ` · ${en ? '' : '%'}${Math.floor(got * 100 / all)}${en ? '%' : ''}` : ''), true);
  }
  end() {
    const f = this.now;
    if (this.why || !f) return;
    if (this.entry.dir) {
      f.crc = ~f.crc >>> 0;
      this.fresh[f.head] = this.header(f, false);
      this.files.push(f);
    }
    // Biriken parçalar blob'a geçer: tarayıcı onu diske alabilir.
    if (this.held > 3e7) { this.parts.push(new Blob(this.fresh)); this.fresh = []; this.held = 0; }
  }
  /** Zip'in dosya başlığı ya da sondaki dizindeki karşılığı. */
  header(f, index) {
    const name = new TextEncoder().encode(f.name), n = index ? 46 : 30;
    const b = new Uint8Array(n + name.length), v = new DataView(b.buffer), o = index ? 2 : 0;
    v.setUint32(0, index ? 0x02014b50 : 0x04034b50, true);
    if (index) v.setUint16(4, 20, true);
    v.setUint16(4 + o, 20, true);
    v.setUint16(6 + o, 0x800, true); // adlar UTF-8
    v.setUint16(12 + o, 0x21, true); // tarih: 1980-01-01
    v.setUint32(14 + o, f.crc, true);
    v.setUint32(18 + o, f.got, true);
    v.setUint32(22 + o, f.got, true);
    v.setUint16(26 + o, name.length, true);
    if (index) v.setUint32(42, f.at, true);
    b.set(name, n);
    return b;
  }
  save() {
    if (this.entry.dir) {
      const at = this.total;
      for (const f of this.files) this.push(this.header(f, true));
      const e = new DataView(new ArrayBuffer(22));
      e.setUint32(0, 0x06054b50, true);
      e.setUint16(8, this.files.length, true);
      e.setUint16(10, this.files.length, true);
      e.setUint32(12, this.total - at, true);
      e.setUint32(16, at, true);
      this.push(new Uint8Array(e.buffer));
    }
    const name = this.entry.name + (this.entry.dir ? '.zip' : '');
    const a = Object.assign(document.createElement('a'), { href: URL.createObjectURL(new Blob([...this.parts, ...this.fresh])), download: name });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60000);
    return name;
  }
}
function take(me, entry) {
  if (me.get || me.putting || !me.link) return note(t('Önce süren aktarım bitsin'));
  me.get = new Take(me, entry);
  progress(t(`Alınıyor: ${entry.name}`), true);
  send({ Get: entry.path });
}
function finish(me, why) {
  const g = me.get;
  me.get = null;
  progress();
  if (!g) return;
  why = g.why ?? why;
  if (!why && g.files.length > 65535) why = 'klasörde çok fazla dosya var';
  note(why ? t(`Dosya alınamadı: ${why}`) : t(`İndirildi: ${g.save()}`));
}

$('gonder').onclick = () => $('sec').click();
$('sec').onchange = () => { const all = [...$('sec').files]; $('sec').value = ''; give(all); };
stage.addEventListener('dragover', e => e.preventDefault());
stage.addEventListener('drop', e => { e.preventDefault(); give([...e.dataTransfer.files]); });
async function give(all) {
  const me = s, link = s?.link;
  if (!link || !ready() || !all.length) return;
  if (me.putting || me.get) return note(t('Önce süren aktarım bitsin'));
  me.putting = true;
  try { await upload(me, link, all, $('dosyalar').hidden ? '' : me.folder?.path ?? ''); } finally { me.putting = false; if (s === me) progress(); }
}
async function upload(me, link, all, dir) {
  for (const f of all) {
    const text = t(`Gönderiliyor: ${f.name}`);
    if ($('dosyalar').hidden) note(text);
    try {
      const head = dir ? { Put: { dir, name: f.name, size: f.size } } : { FileBegin: { name: f.name, size: f.size } };
      if (!await link.put(JSON.stringify(head), new Uint8Array())) return;
      for (let i = 0; i < f.size; i += 131072) {
        const part = new Uint8Array(await f.slice(i, i + 131072).arrayBuffer());
        for (let k = 0; k < part.length; k += 16384) {
          if (s !== me || me.link !== link || !await link.put(undefined, part.subarray(k, k + 16384))) return;
        }
        progress(`${text} · ${en ? '' : '%'}${Math.floor(i * 100 / f.size)}${en ? '%' : ''}`);
      }
      await link.put('"FileEnd"', new Uint8Array());
    } catch (e) {
      console.warn(e);
      note(t(`${f.name} gönderilemedi`));
    }
  }
}

// ---- Sorun bildirme ----
// Yalnızca aşağıdakiler yazılır; kimlik ve parola eklenmez. Göndermeden önce kişi görür, düzeltir.
$('bildir').onclick = e => {
  const body = `${en ? 'What were you doing, and what happened?' : 'Ne yapıyordunuz, ne oldu?'}\n\n\n---\n`
    + `${en ? 'Page' : 'Sayfa'}: ${location.pathname}\nUser-Agent: ${navigator.userAgent}\n`
    + `VideoDecoder: ${'VideoDecoder' in globalThis}, WebRTC: ${'RTCPeerConnection' in globalThis}\n`
    + (lastError ? `${en ? 'Last error' : 'Son hata'}: ${t(lastError)}\n` : '');
  e.currentTarget.href = 'https://github.com/utkuince07/RivaDesk/issues/new?' + new URLSearchParams({ body });
};
if (en) load().catch(() => {});
