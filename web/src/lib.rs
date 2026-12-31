//! İzleyicinin tarayıcıda çalışan çekirdeği: ağ, şifreleme ve mesajlar. Mesajlar ve şifreleme
//! uygulamayla aynı dosyalardandır; görüntüyü çözen ve arayüzü çizen `site/varlik/baglan.js`.
#![allow(dead_code)]
#[path = "../../src/crypto.rs"]
mod crypto;
#[path = "../../src/dil.rs"]
mod dil;
#[path = "../../src/flow.rs"]
mod flow;
#[path = "../../src/proto.rs"]
mod proto;
mod channel;
#[path = "../../src/sound.rs"]
mod sound;

use anyhow::{bail, ensure, Context, Result};
use iroh::endpoint::{presets, Connection, QuicTransportConfig, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, PublicKey};
use js_sys::{Array, Function, Int16Array, Uint32Array, Uint8Array};
pub(crate) use n0_future::time::timeout;
use n0_future::time::{interval, Duration, Instant};
use proto::*;
use std::cell::Cell;
use std::rc::Rc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use wasm_bindgen::prelude::*;

const ALPN: &[u8] = b"rivadesk/1";

/// Metnin İngilizcesi; sözlük uygulamanınkidir.
#[wasm_bindgen]
pub fn english(s: &str) -> String {
    dil::set_english(true);
    dil::t(s).into_owned()
}

/// Açık oturum. Olaylar `on(ad, ...)` ile bildirilir; sonuncusu hep `end`dir.
#[wasm_bindgen]
pub struct Link {
    tx: mpsc::UnboundedSender<ToHost>,
    /// Dosya parçaları ayrı ve sınırlı kuyrukta: girdi hep önce gider.
    bulk: mpsc::Sender<ToHost>,
}

#[wasm_bindgen]
impl Link {
    /// `node`: kimlik hizmetinin verdiği açık anahtar. `video`: tarayıcı VP9 çözebiliyor.
    /// `resume`: kopan oturumun anahtarı ya da boş.
    #[wasm_bindgen(constructor)]
    pub fn new(node: String, password: String, name: String, video: bool, resume: Vec<u8>, on: Function) -> Link {
        Link::start(Way::Relay(node), password, name, video, resume, on)
    }

    /// Süren oturumu tarayıcının açtığı doğrudan kanala taşır; `resume` boş olamaz.
    pub fn direct(
        channel: web_sys::RtcDataChannel,
        password: String,
        name: String,
        video: bool,
        resume: Vec<u8>,
        on: Function,
    ) -> Link {
        Link::start(Way::Direct(channel::open(channel)), password, name, video, resume, on)
    }

    fn start(way: Way, password: String, name: String, video: bool, resume: Vec<u8>, on: Function) -> Link {
        let (tx, rx) = mpsc::unbounded_channel();
        let (bulk, bulk_rx) = mpsc::channel(2);
        let on = On(Rc::new(on));
        wasm_bindgen_futures::spawn_local(async move {
            let hello = ToHost::Hello {
                // 2: video göndermeyen sürüm; karşı taraf yalnızca JPEG yollar.
                version: if video { VERSION } else { MIN_VERSION },
                name,
                resume: resume.try_into().ok(),
            };
            let (why, again) = match run(way, &password, hello, rx, bulk_rx, &on).await {
                Ok(()) => ("Bağlantı kapatıldı".to_string(), false),
                Err(e) => {
                    let last = e.is::<Fatal>() || e.is::<crypto::WrongPassword>();
                    (if last { e.to_string() } else { format!("{e:#}") }, !last)
                }
            };
            on.call("end", &[why.into(), again.into()]);
        });
        Link { tx, bulk }
    }

    /// `ToHost` mesajı, JSON olarak.
    pub fn send(&self, json: &str) -> Result<(), JsError> {
        let _ = self.tx.send(serde_json::from_str(json)?);
        Ok(())
    }

    /// Dosyanın başı, parçası ya da sonu; sıra gelene kadar bekletir. Oturum kapandıysa `false`.
    /// Söz `Link`e bağlı değildir: aktarım sürerken de oturum kapatılabilir (`free`).
    pub fn put(&self, json: Option<String>, chunk: Vec<u8>) -> Result<js_sys::Promise, JsError> {
        let m = match json {
            Some(j) => serde_json::from_str(&j)?,
            None => ToHost::FileChunk(chunk),
        };
        let bulk = self.bulk.clone();
        Ok(wasm_bindgen_futures::future_to_promise(async move { Ok(bulk.send(m).await.is_ok().into()) }))
    }
}

enum Way {
    Relay(String),
    Direct(tokio::io::DuplexStream),
}

/// Yeniden denemenin anlamsız olduğu hata.
#[derive(Debug)]
struct Fatal(String);
impl std::fmt::Display for Fatal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fatal {}

#[derive(Clone)]
struct On(Rc<Function>);
impl On {
    fn call(&self, what: &str, args: &[JsValue]) {
        let a = Array::of1(&what.into());
        args.iter().for_each(|v| {
            a.push(v);
        });
        let _ = self.0.apply(&JsValue::NULL, &a);
    }
    fn json(&self, what: &str, v: &impl serde::Serialize) {
        self.call(what, &[serde_json::to_string(v).unwrap_or_default().into()]);
    }
}

async fn dial(node: &str) -> Result<(Endpoint, Connection, SendStream, RecvStream)> {
    let node: PublicKey = node.parse().context("kimlik hizmetinden bozuk yanıt")?;
    let transport = QuicTransportConfig::builder()
        .keep_alive_interval(Duration::from_secs(5))
        .send_window(1024 * 1024)
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .build();
    let ep = Endpoint::builder(presets::N0).transport_config(transport).bind().await.context("ağ açılamadı")?;
    let open = async {
        let conn = ep.connect(node, ALPN).await?;
        let (send, recv) = conn.open_bi().await?;
        Ok::<_, anyhow::Error>((conn, send, recv))
    };
    match timeout(Duration::from_secs(20), open).await {
        Ok(Ok((conn, send, recv))) => Ok((ep, conn, send, recv)),
        r => {
            if let Ok(Err(e)) = r {
                web_log(&format!("internet bağlantısı: {e:#}"));
            }
            ep.close().await;
            bail!("Bu kimlik çevrimdışı ya da yok")
        }
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = warn)]
    fn web_log(s: &str);
}

async fn run(
    way: Way,
    password: &str,
    hello_msg: ToHost,
    mut rx: mpsc::UnboundedReceiver<ToHost>,
    bulk: mpsc::Receiver<ToHost>,
    on: &On,
) -> Result<()> {
    // Kullanıcı vazgeçerse (`Link` bırakılırsa) kanal kapanır.
    async fn gone(rx: &mut mpsc::UnboundedReceiver<ToHost>) {
        while rx.recv().await.is_some() {}
    }
    let node = match way {
        Way::Direct(c) => {
            let (recv, send) = tokio::io::split(c);
            return session(send, recv, password, hello_msg, &mut rx, bulk, on).await;
        }
        Way::Relay(node) => node,
    };
    let (ep, conn, send, recv) = tokio::select! {
        r = dial(&node) => r?,
        _ = gone(&mut rx) => return Ok(()),
    };
    let r = session(send, recv, password, hello_msg, &mut rx, bulk, on).await;
    conn.close(VarInt::from_u32(0), b"");
    ep.close().await;
    r
}

async fn session(
    send: impl AsyncWrite + Unpin,
    recv: impl AsyncRead + Unpin,
    password: &str,
    hello_msg: ToHost,
    rx: &mut mpsc::UnboundedReceiver<ToHost>,
    mut bulk: mpsc::Receiver<ToHost>,
    on: &On,
) -> Result<()> {
    let (mut r, mut w) = crypto::handshake_viewer(recv, send, password).await?;
    let fresh = matches!(hello_msg, ToHost::Hello { resume: None, .. });
    w.send(&hello_msg).await?;
    if fresh {
        on.call("waiting", &[]);
    }
    let first = tokio::select! {
        m = timeout(Duration::from_secs(140), r.recv()) => m.context("Karşı taraf yanıt vermedi")??,
        m = async { while rx.recv().await.is_some() {} } => return Ok(m),
    };
    match first {
        ToViewer::Accepted(info) => {
            let key = Uint8Array::from(info.resume.as_slice());
            let json = serde_json::to_string(&info)?;
            on.call("accepted", &[json.into(), key.into()]);
        }
        ToViewer::Rejected(why) => bail!(Fatal(why)),
        _ => bail!("beklenmeyen mesaj"),
    }
    w.send(&hello()).await?;

    let level = Rc::new(Cell::new(0u32));
    let epoch = Instant::now();
    let (got_tx, mut got_rx) = mpsc::unbounded_channel::<ToHost>();
    let flow = flow::Flow::default();
    let ms = || epoch.elapsed().as_millis() as u64;
    let writer = async {
        let mut ping = interval(Duration::from_secs(2));
        loop {
            let msg = tokio::select! {
                biased;
                m = rx.recv() => match m {
                    Some(m) => m,
                    None => return Ok(()),
                },
                _ = ping.tick() => ToHost::Ping(epoch.elapsed().as_micros() as u64),
                Some(m) = got_rx.recv() => m,
                _ = flow.wait(), if !flow.open() => continue,
                Some(m) = bulk.recv(), if flow.open() => m,
            };
            if let ToHost::FileChunk(d) = &msg {
                flow.sent(d.len(), ms());
            }
            // Eski sürüm tanımadığı mesajda bağlantıyı koparır.
            if msg.level() > level.get() {
                continue;
            }
            timeout(DEAD_AFTER, w.send(&msg)).await.context("Karşı taraf yanıt vermiyor")??;
        }
    };
    let reader = async {
        let (mut size, mut took) = ((0u32, 0u32), 0);
        let fits = |x: u32, w: u32, max: u32| w > 0 && x.checked_add(w).is_some_and(|e| e <= max);
        let (mut rects, mut videos) = (Array::new(), Array::new());
        loop {
            let msg = timeout(DEAD_AFTER, r.recv()).await.context("Karşı taraf yanıt vermiyor")??;
            match msg {
                ToViewer::Resize { w, h } => {
                    ensure!((1..=MAX_DIM).contains(&w) && (1..=MAX_DIM).contains(&h), "geçersiz ekran boyutu");
                    size = (w, h);
                    on.call("resize", &[w.into(), h.into()]);
                }
                ToViewer::Rect { x, y, w, h, jpeg } => {
                    ensure!(fits(x, w, size.0) && fits(y, h, size.1) && rects.length() < 100_000, "geçersiz bölge");
                    rects.push(&Array::of5(
                        &x.into(),
                        &y.into(),
                        &w.into(),
                        &h.into(),
                        &Uint8Array::from(jpeg.as_slice()),
                    ));
                }
                ToViewer::Video { data, rects } => {
                    let ok = |r: &(u32, u32, u32, u32)| fits(r.0, r.2, size.0) && fits(r.1, r.3, size.1);
                    ensure!(videos.length() < 100 && rects.iter().all(ok), "geçersiz bölge");
                    let flat: Vec<u32> = rects.iter().flat_map(|r| [r.0, r.1, r.2, r.3]).collect();
                    videos.push(&Array::of2(&Uint8Array::from(data.as_slice()), &Uint32Array::from(flat.as_slice())));
                }
                ToViewer::FrameEnd(n) => {
                    if level.get() >= 5 {
                        let _ = got_tx.send(ToHost::Got(n));
                    }
                    let (r, v) = (std::mem::take(&mut rects), std::mem::take(&mut videos));
                    on.call("frame", &[(n as f64).into(), r.into(), v.into()]);
                }
                ToViewer::Clipboard(t) if t.len() <= MAX_CLIPBOARD => on.call("clipboard", &[t.into()]),
                ToViewer::Pong(t) if hello_level(t).is_some() => {}
                ToViewer::Pong(t) => {
                    let now = epoch.elapsed().as_micros() as u64;
                    on.call("latency", &[(now.saturating_sub(t) as f64 / 1000.0).into()]);
                }
                ToViewer::Notice(t) => on.call("notice", &[t.into()]),
                ToViewer::Features(f) => {
                    level.set(f.version);
                    if f.version >= 8 && !flow.on() {
                        flow.start();
                    }
                    on.json("features", &f);
                }
                ToViewer::Chat(t) => on.call("chat", &[t.chars().take(MAX_CHAT).collect::<String>().into()]),
                ToViewer::Listing(l) => on.json("listing", &l),
                ToViewer::Sound(d) => on.call("sound", &[Int16Array::from(sound::decode(&d)?.as_slice()).into()]),
                ToViewer::FileBegin { name, size } => on.call("file", &[name.into(), (size as f64).into()]),
                ToViewer::Took(n) => flow.took(n, ms()),
                ToViewer::FileChunk(d) => {
                    on.call("chunk", &[Uint8Array::from(d.as_slice()).into()]);
                    took += d.len() as u64;
                    if flow.on() {
                        let _ = got_tx.send(ToHost::Took(took));
                    }
                }
                ToViewer::FileEnd => on.call("fileEnd", &[]),
                ToViewer::GetDone(e) => on.call("getDone", &[e.map_or(JsValue::NULL, Into::into)]),
                ToViewer::Blank(b) => on.call("blank", &[b.into()]),
                ToViewer::Rtc(sdp) => on.call("rtc", &[sdp.into()]),
                ToViewer::Rejected(why) => bail!(Fatal(why)),
                ToViewer::Ping | ToViewer::Accepted(_) | ToViewer::Clipboard(_) => {}
            }
        }
    };
    tokio::select! {
        r = writer => r,
        r = reader => r,
    }
}
