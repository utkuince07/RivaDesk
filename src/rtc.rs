//! Tarayıcıyla doğrudan yol (WebRTC veri kanalı). Tarayıcılar iroh'un doğrudan bağlantısını
//! kuramaz; oturum aktarıcıdan başlar, teklif ve yanıt o şifreli oturumdan geçer, kanal açılınca
//! izleyen aynı oturumu buradan sürdürür. Parola doğrulaması ve şifreleme kanalın içinde yinelenir.
use anyhow::{ensure, Context, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket as StdSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};
use str0m::change::SdpOffer;
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc, RtcConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

/// Yönlendiricinin dışarıda gösterdiği adresi söyleyen açık hizmetler.
const STUN: [&str; 2] = ["stun.cloudflare.com:3478", "stun.l.google.com:19302"];
const STUN_WAIT: Duration = Duration::from_millis(1200);
/// Doğrudan yol bu sürede kurulmazsa vazgeçilir, oturum aktarıcıda kalır.
const OPEN_WAIT: Duration = Duration::from_secs(20);
const PIECE: usize = 16 * 1024;
/// Hatta bekleyen verinin sınırları; arası `Flow` ile hattın hızına göre seçilir.
const BACKLOG: std::ops::Range<usize> = 48 * 1024..512 * 1024;

/// Hatta yaklaşık 200 ms'lik veri tutar: azı hattı boş bırakır, fazlası görüntüyü geciktirir.
struct Flow {
    limit: usize,
    /// Bu dilimde yazılan ve dilim başında bekleyen bayt.
    wrote: usize,
    before: usize,
    since: Instant,
    full: bool,
}

impl Flow {
    fn new(now: Instant) -> Self {
        Flow { limit: BACKLOG.start, wrote: 0, before: 0, since: now, full: false }
    }

    /// `waiting`: şu an bekleyen bayt. Yeni veri alınabiliyorsa `true`.
    fn room(&mut self, waiting: usize, now: Instant) -> bool {
        self.full |= waiting >= self.limit;
        let t = now.duration_since(self.since).as_secs_f64();
        if t >= 0.1 {
            // Hat ancak doluyken ölçülür; boşken hızı bilinmez.
            if self.full {
                let sent = (self.before + self.wrote).saturating_sub(waiting) as f64;
                let want = (sent / t * 0.2).max(self.limit as f64 * 0.8);
                self.limit = (want as usize).clamp(BACKLOG.start, BACKLOG.end);
            }
            (self.wrote, self.before, self.since, self.full) = (0, waiting, now, false);
        }
        waiting < self.limit
    }
}

type Packet = (SocketAddr, SocketAddr, Vec<u8>);

/// Tarayıcının teklifine yanıt ve kanal açılınca gelecek bağlantı.
pub async fn answer(offer: &str) -> Result<(String, oneshot::Receiver<DuplexStream>)> {
    ensure!(offer.len() < 32 * 1024, "teklif çok uzun");
    // Tarayıcı yerel adresini rastgele bir ".local" adıyla gizler; gerçek adres ilk pakette görülür.
    let offer: String =
        offer.lines().filter(|l| !(l.starts_with("a=candidate") && l.contains(".local"))).flat_map(|l| [l, "\r\n"]).collect();
    let offer = SdpOffer::from_sdp_string(&offer).context("teklif okunamadı")?;
    let mut rtc = config().build(Instant::now());

    let sockets = sockets();
    ensure!(!sockets.is_empty(), "ağ kartı yok");
    let servers = servers().await;
    let outside = sockets.iter().map(|(s, a)| outside(s, *a, &servers));
    let outside = join(outside).await;
    for ((_, local), public) in sockets.iter().zip(outside) {
        rtc.add_local_candidate(Candidate::host(*local, "udp")?);
        if let Some(p) = public.filter(|p| p != local) {
            rtc.add_local_candidate(Candidate::server_reflexive(p, *local, "udp")?);
        }
    }
    let answer = rtc.sdp_api().accept_offer(offer)?.to_sdp_string();
    let (tx, rx) = oneshot::channel();
    tokio::spawn(async move {
        if let Err(e) = run(rtc, sockets, tx).await {
            eprintln!("doğrudan yol: {e:#}");
        }
    });
    Ok((answer, rx))
}

fn config() -> RtcConfig {
    let crypto = Arc::new(str0m::crypto::from_feature_flags());
    // `run` hattı `BACKLOG` ile kendisi sınırlar; kanal hiçbir zaman ondan önce dolmasın.
    RtcConfig::new().clear_codecs().set_crypto_provider(crypto).set_sctp_max_buffered_amount(BACKLOG.end + 4 * PIECE)
}

/// Her ağ kartı için bir soket: gelen paketin hangi adrese geldiği böyle bilinir.
fn sockets() -> Vec<(Arc<UdpSocket>, SocketAddr)> {
    let usable = |ip: &IpAddr| match ip {
        IpAddr::V4(a) => !a.is_loopback() && !a.is_link_local() && !a.is_unspecified(),
        IpAddr::V6(a) => !a.is_loopback() && !a.is_unspecified() && !a.is_unicast_link_local(),
    };
    // İnternete çıkan adres hep başta; kartların listesi alınamasa da o yeter. `connect` paket göndermez.
    let way = |any: &str, far: &str| {
        let s = StdSocket::bind(any).ok()?;
        s.connect(far).ok()?;
        Some(s.local_addr().ok()?.ip())
    };
    let main = [way("0.0.0.0:0", "1.1.1.1:9"), way("[::]:0", "[2606:4700:4700::1111]:9")];
    let cards = if_addrs::get_if_addrs().unwrap_or_default();
    let mut ips: Vec<IpAddr> = Vec::new();
    for ip in main.into_iter().flatten().chain(cards.iter().map(|i| i.ip())).filter(usable) {
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips.sort_by_key(IpAddr::is_ipv6);
    let open = |ip: IpAddr| {
        let s = StdSocket::bind((ip, 0)).ok()?;
        s.set_nonblocking(true).ok()?;
        let at = s.local_addr().ok()?;
        Some((Arc::new(UdpSocket::from_std(s).ok()?), SocketAddr::new(at.ip(), at.port())))
    };
    ips.into_iter().filter_map(open).take(10).collect()
}

async fn join<T>(all: impl Iterator<Item = impl std::future::Future<Output = T>>) -> Vec<T> {
    let mut all: Vec<_> = all.map(|f| (Box::pin(f), None)).collect();
    std::future::poll_fn(|cx| {
        let mut done = true;
        for (f, out) in &mut all {
            if out.is_none() {
                match f.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => *out = Some(v),
                    _ => done = false,
                }
            }
        }
        if done { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }
    })
    .await;
    all.into_iter().filter_map(|(_, v)| v).collect()
}

async fn servers() -> Vec<SocketAddr> {
    let find = |name| async move {
        let all = tokio::time::timeout(STUN_WAIT, tokio::net::lookup_host(name)).await.ok()?.ok()?;
        all.into_iter().find(SocketAddr::is_ipv4)
    };
    join(STUN.into_iter().map(find)).await.into_iter().flatten().collect()
}

/// Soketin internetten görünen adresi.
async fn outside(s: &UdpSocket, local: SocketAddr, servers: &[SocketAddr]) -> Option<SocketAddr> {
    if local.is_ipv6() || servers.is_empty() {
        return None; // IPv6'da adres çevrilmez
    }
    let id: [u8; 12] = rand::random();
    let mut ask = [0u8; 20];
    ask[1] = 1;
    ask[4..8].copy_from_slice(&COOKIE);
    ask[8..].copy_from_slice(&id);
    let work = async {
        let mut buf = [0u8; 1500];
        loop {
            for a in servers {
                let _ = s.send_to(&ask, a).await;
            }
            let read = async {
                loop {
                    match s.recv_from(&mut buf).await {
                        Ok((n, _)) => if let Some(a) = mapped(&buf[..n], &id) { return a },
                        Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
                    }
                }
            };
            if let Ok(a) = tokio::time::timeout(Duration::from_millis(300), read).await {
                return a;
            }
        }
    };
    tokio::time::timeout(STUN_WAIT, work).await.ok()
}

const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

/// STUN yanıtındaki XOR-MAPPED-ADDRESS (RFC 8489).
fn mapped(p: &[u8], id: &[u8; 12]) -> Option<SocketAddr> {
    if p.get(..2)? != [1, 1] || p.get(4..8)? != COOKIE || p.get(8..20)? != id {
        return None;
    }
    let mut rest = &p[20..];
    loop {
        let (kind, len) = (u16::from_be_bytes(rest.get(..2)?.try_into().ok()?), u16::from_be_bytes(rest.get(2..4)?.try_into().ok()?) as usize);
        let v = rest.get(4..4 + len)?;
        if kind == 0x20 && len >= 8 && v[1] == 1 {
            let port = u16::from_be_bytes([v[2] ^ COOKIE[0], v[3] ^ COOKIE[1]]);
            let ip: [u8; 4] = std::array::from_fn(|i| v[4 + i] ^ COOKIE[i]);
            return Some((Ipv4Addr::from(ip), port).into());
        }
        rest = rest.get(4 + len.next_multiple_of(4)..)?;
    }
}

async fn run(mut rtc: Rtc, sockets: Vec<(Arc<UdpSocket>, SocketAddr)>, open: oneshot::Sender<DuplexStream>) -> Result<()> {
    let (net_tx, mut net) = mpsc::channel::<Packet>(512);
    // Görev bitince okuyucular da biter.
    let mut readers = JoinSet::new();
    for (s, at) in &sockets {
        let (s, at, tx) = (s.clone(), *at, net_tx.clone());
        readers.spawn(async move {
            let mut buf = vec![0u8; 2048];
            loop {
                match s.recv_from(&mut buf).await {
                    Ok((n, from)) => if tx.send((from, at, buf[..n].to_vec())).await.is_err() { return },
                    // Windows, ulaşılamayan adrese giden paketin hatasını burada bildirir.
                    Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
                }
            }
        });
    }
    let started = Instant::now();
    let mut open = Some(open);
    let mut link: Option<(ChannelId, tokio::io::ReadHalf<DuplexStream>, tokio::io::WriteHalf<DuplexStream>)> = None;
    let mut incoming: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; PIECE];
    // Oturum bitince son mesajın gitmesi, sonra karşı tarafın kapanışı öğrenmesi beklenir.
    let mut closing: Option<Instant> = None;
    let mut told: Option<Instant> = None;
    let mut flow = Flow::new(Instant::now());
    // Saati bilmeyen kütüphane, karşıdan paket gelmeden kendi yoklamalarına başlamaz.
    rtc.handle_input(Input::Timeout(Instant::now()))?;
    loop {
        let wake = loop {
            match rtc.poll_output()? {
                Output::Timeout(t) => break t,
                Output::Transmit(t) => {
                    if let Some((s, _)) = sockets.iter().find(|(_, a)| *a == t.source) {
                        // Ulaşılamayan aday adresler olağandır.
                        let _ = s.send_to(&t.contents, t.destination).await;
                    }
                }
                Output::Event(Event::ChannelOpen(id, _)) if link.is_none() => {
                    let (ours, theirs) = tokio::io::duplex(PIECE);
                    if open.take().is_none_or(|o| o.send(theirs).is_err()) {
                        return Ok(()); // oturum bu arada bitmiş
                    }
                    let (r, w) = tokio::io::split(ours);
                    link = Some((id, r, w));
                }
                Output::Event(Event::ChannelData(d)) => {
                    ensure!(incoming.len() + d.data.len() < 16 * 1024 * 1024, "gelen veri işlenemiyor");
                    incoming.extend_from_slice(&d.data);
                }
                Output::Event(Event::ChannelClose(_)) if told.is_none() => {
                    if let Some((_, _, w)) = &mut link {
                        let _ = tokio::time::timeout(Duration::from_secs(2), w.write_all(&incoming)).await;
                    }
                    return Ok(());
                }
                Output::Event(_) => {}
            }
        };
        if !rtc.is_alive() || (link.is_none() && started.elapsed() > OPEN_WAIT) {
            return Ok(());
        }
        let waiting = link.as_ref().and_then(|l| Some(rtc.channel(l.0)?.buffered_amount())).unwrap_or(0);
        let room = flow.room(waiting, Instant::now());
        let past = |t: Option<Instant>, ms| t.is_some_and(|t| t.elapsed() > Duration::from_millis(ms));
        if past(closing, 3000) || past(told, 300) {
            return Ok(());
        }
        if let (Some(_), 0, None, Some((id, ..))) = (closing, waiting, told, &link) {
            told = Some(Instant::now());
            rtc.direct_api().close_data_channel(*id);
            continue;
        }
        let wake = if closing.is_some() { wake.min(Instant::now() + Duration::from_millis(50)) } else { wake };
        let (id, mut r, mut w) = match &mut link {
            Some((id, r, w)) => (Some(*id), Some(r), Some(w)),
            None => (None, None, None),
        };
        tokio::select! {
            p = net.recv() => {
                let (source, destination, data) = p.context("ağ kapandı")?;
                // WebRTC'ye ait olmayan paket oturumu düşürmesin.
                if let Ok(contents) = data.as_slice().try_into() {
                    let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                    rtc.handle_input(Input::Receive(Instant::now(), packet))?;
                }
            }
            _ = tokio::time::sleep_until(wake.into()) => rtc.handle_input(Input::Timeout(Instant::now()))?,
            n = async { r.as_mut().unwrap().read(&mut buf).await }, if r.is_some() && closing.is_none() && room => {
                match n {
                    Ok(n) if n > 0 => {
                        let mut c = rtc.channel(id.unwrap()).context("kanal kapandı")?;
                        ensure!(c.write(true, &buf[..n])?, "kanal dolu");
                        flow.wrote += n;
                    }
                    _ => closing = Some(Instant::now()),
                }
            }
            n = async { w.as_mut().unwrap().write(&incoming).await }, if w.is_some() && !incoming.is_empty() => {
                match n {
                    Ok(n) if n > 0 => drop(incoming.drain(..n)),
                    _ => incoming.clear(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_public_address() {
        let id = *b"abcdefghijkl";
        // Önce tanınmayan bir öznitelik, sonra 192.0.2.1:32853.
        let mut p = vec![1, 1, 0, 20, 0x21, 0x12, 0xa4, 0x42];
        p.extend(id);
        p.extend([0x80, 0x22, 0, 3, b'a', b'b', b'c', 0]);
        p.extend([0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        assert_eq!(mapped(&p, &id), Some("192.0.2.1:32853".parse().unwrap()));
        assert_eq!(mapped(&p, b"baska-istek!"), None);
        for n in 0..p.len() {
            assert_eq!(mapped(&p[..n], &id), None);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn carries_bytes_both_ways_and_closes() {
        // Tarayıcının yerine geçen teklif sahibi.
        let mut rtc = config().build(Instant::now());
        let sockets = sockets();
        if sockets.is_empty() {
            return; // ağsız makine
        }
        for (_, a) in &sockets {
            rtc.add_local_candidate(Candidate::host(*a, "udp").unwrap());
        }
        let mut api = rtc.sdp_api();
        api.add_channel("riva".into());
        let (offer, pending) = api.apply().unwrap();
        let hidden = "a=candidate:1 1 udp 2113937151 0b1c-gizli.local 50000 typ host\r\n";
        let (sdp, theirs) = answer(&(offer.to_sdp_string() + hidden)).await.unwrap();
        let sdp = str0m::change::SdpAnswer::from_sdp_string(&sdp).unwrap();
        rtc.sdp_api().accept_answer(pending, sdp).unwrap();
        let (tx, ours) = oneshot::channel();
        tokio::spawn(run(rtc, sockets, tx));

        let wait = Duration::from_secs(30);
        let (mut a, mut b) = (
            tokio::time::timeout(wait, ours).await.unwrap().unwrap(),
            tokio::time::timeout(wait, theirs).await.unwrap().unwrap(),
        );
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 / 5) as u8).collect();
        let copy = big.clone();
        let sent = tokio::spawn(async move {
            b.write_all(&copy).await.unwrap();
            let mut small = [0; 5];
            b.read_exact(&mut small).await.unwrap();
            assert_eq!(&small, b"selam");
            b.write_all(b"son").await.unwrap(); // kapanmadan önce ulaşmalı
        });
        a.write_all(b"selam").await.unwrap();
        let mut got = Vec::new();
        tokio::time::timeout(wait, a.read_to_end(&mut got)).await.unwrap().unwrap();
        sent.await.unwrap();
        assert!(got[..big.len()] == big[..] && &got[big.len()..] == b"son");
    }
}
