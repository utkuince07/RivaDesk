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

let core; // bir kez yüklenir
const load = () => core ??= import('./cekirdek.js').then(async m => { await m.default(); return m; })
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
  return `Tarayıcı (${b})`;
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
  if (!/^[1-9]\d{8}$/.test(id)) { fail('Kimlik 9 haneli olmalı'); idBox.focus(); return; }
  const me = s = {
    id, password, resume: new Uint8Array(), attempt: 0, level: 0, info: null, w: 0, h: 0,
    queue: Promise.resolve(), frames: 0, bytes: 0, latency: 0, zoom: 1, px: 0, py: 0,
  };
  $('oturum').hidden = false;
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
  while (me.putting) await new Promise(ok => setTimeout(ok, 300)); // dosya yarım kalmasın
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
  $('durum').textContent = text ?? '';
  $('bekle').hidden = !text;
}
const fail = t => { $('hata').textContent = t; };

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
  $('konus').hidden = true;
  $('sohbet').ariaExpanded = $('ses').ariaPressed = 'false';
  document.documentElement.classList.remove('bagli');
  document.title = 'Tarayıcıdan bağlan | Riva Desk';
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
    const m = $('ekranlar'), at = me.monitor ?? 0;
    m.replaceChildren(...monitors.map((t, i) => new Option(t, i, false, i === at)));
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
  notice: (me, t) => note(t),
  chat(me, t) {
    line(t, false);
    if ($('konus').hidden) note(`${me.info.name}: ${t}`);
  },
  sound(me, pcm) { play(me, pcm); },
  end(me, why, again) {
    if (!again || !me.resume.length) return leave(why);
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
  $('hiz').textContent = `${Math.round(s.latency)} ms · ${s.frames} kare/sn · ${(s.bytes * 8e-6).toFixed(1).replace('.', ',')} Mbit/sn · ${s.direct ? 'doğrudan' : 'aktarıcı'}`;
  s.frames = s.bytes = 0;
  // Karşı taraf en geç iki saniyede bir ses verir. Doğrudan yol sustuysa kopmuştur, aktarıcıya dönülür.
  if (s.direct && s.link && s.quiet++ >= 5) on.end(s, 'Doğrudan yol koptu', true);
}, 1000);

function note(t) {
  const p = Object.assign(document.createElement('p'), { textContent: t });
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

/** Ekrandaki parmaklar ve o anki hareketin türü. */
const fingers = new Map();
let gesture = null;

stage.addEventListener('pointerdown', e => {
  if (!ready() || !onScreen(e)) return;
  e.preventDefault();
  stage.setPointerCapture(e.pointerId);
  if (e.pointerType !== 'touch') {
    box.focus({ preventScroll: true });
    move(e);
    if (BUTTONS[e.button]) press(BUTTONS[e.button], true, mods(e));
    return;
  }
  fingers.set(e.pointerId, e);
  if (fingers.size === 1) {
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
  $('ses').ariaLabel = s.sound ? 'Sesi kapat' : 'Sesi aç';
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
  $('sohbet').ariaExpanded = open;
  if (open) $('mesaj').focus(); else back();
};
$('soyle').onsubmit = e => {
  e.preventDefault();
  const t = $('mesaj').value.trim();
  if (!t) return;
  if (s.level < 4) { note('Karşı taraftaki Riva Desk eski, sohbet desteklemiyor.'); return; }
  send({ Chat: t });
  line(t, true);
  $('mesaj').value = '';
};

$('dosya').onclick = () => $('sec').click();
$('sec').onchange = async () => {
  const me = s, link = s?.link, files = [...$('sec').files];
  $('sec').value = '';
  if (!link || !ready()) return;
  me.putting = true;
  try { await upload(me, link, files); } finally { me.putting = false; }
};
async function upload(me, link, files) {
  for (const f of files) {
    note(`Gönderiliyor: ${f.name}`);
    try {
      if (!await link.put(JSON.stringify({ FileBegin: { name: f.name, size: f.size } }), new Uint8Array())) return;
      for (let i = 0; i < f.size; i += 131072) {
        const part = new Uint8Array(await f.slice(i, i + 131072).arrayBuffer());
        if (s !== me || me.link !== link || !await link.put(undefined, part)) return;
      }
      await link.put('"FileEnd"', new Uint8Array());
    } catch (e) {
      console.warn(e);
      note(`${f.name} gönderilemedi`);
    }
  }
}
