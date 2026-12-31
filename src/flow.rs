//! Dosya aktarımının hızı. Parçalar hattın taşıyabildiğinden önde gitmez; gitseydi görüntü ve
//! tuşlar yavaş hatta dakikalarca arkalarında beklerdi. Karşı taraf aldığını `Took` ile bildirir.
use std::collections::VecDeque;
use std::sync::Mutex;
use tokio::sync::Notify;

const MIN: u64 = 32 * 1024;
const MAX: u64 = 8 * 1024 * 1024;
/// Hattın kendi gecikmesine eklenen beklemenin (ms) altında hızlanılır, üstünde yavaşlanır.
const CALM: u64 = 80;
const BUSY: u64 = 250;

#[derive(Default)]
struct State {
    /// Karşı taraf `Took` gönderiyor; yoksa sınır konmaz.
    on: bool,
    sent: u64,
    took: u64,
    window: u64,
    /// Yoldaki parçalar: sonuna dek gönderilen toplam ve gönderildiği an.
    marks: VecDeque<(u64, u64)>,
    base: u64,
}

#[derive(Default)]
pub struct Flow {
    state: Mutex<State>,
    /// Yeni parça gönderilebilir oldu.
    wake: Notify,
}

impl Flow {
    pub fn start(&self) {
        let mut s = self.state.lock().unwrap();
        (s.on, s.window, s.base) = (true, MIN * 2, u64::MAX);
    }

    pub fn on(&self) -> bool {
        self.state.lock().unwrap().on
    }

    pub fn open(&self) -> bool {
        let s = self.state.lock().unwrap();
        !s.on || s.sent - s.took < s.window
    }

    pub async fn wait(&self) {
        self.wake.notified().await
    }

    /// `now`: herhangi bir başlangıçtan beri geçen milisaniye.
    pub fn sent(&self, bytes: usize, now: u64) {
        let mut s = self.state.lock().unwrap();
        if s.on {
            s.sent += bytes as u64;
            let mark = (s.sent, now);
            s.marks.push_back(mark);
        }
    }

    /// Karşı taraf başından beri `total` bayt aldı.
    pub fn took(&self, total: u64, now: u64) {
        let mut s = self.state.lock().unwrap();
        // Karşı tarafın yanlış sayısı taşmaya yol açmasın.
        let total = total.clamp(s.took, s.sent);
        let full = (s.sent - s.took) * 2 >= s.window;
        while let Some(&(end, at)) = s.marks.front().filter(|m| m.0 <= total) {
            s.marks.pop_front();
            let (len, delay) = (end - s.took, now.saturating_sub(at));
            s.took = end;
            s.base = s.base.min(delay);
            match delay - s.base {
                q if q < CALM && full => s.window = (s.window + len).min(MAX),
                q if q > BUSY => s.window = s.window.saturating_sub(len).max(MIN),
                _ => {}
            }
        }
        drop(s);
        self.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rate` bayt/ms taşıyan, `delay` ms gecikmeli hat; hattaki en uzun bekleme ve taşınan toplam.
    fn run(rate: u64, delay: u64) -> (u64, u64) {
        const PART: u64 = 16 * 1024;
        let f = Flow::default();
        f.start();
        // (varış anı, toplam)
        let mut road: VecDeque<(u64, u64)> = VecDeque::new();
        let (mut free, mut sent, mut took, mut worst) = (0, 0, 0, 0);
        for now in 0..20_000 {
            while let Some(&(at, n)) = road.front().filter(|r| r.0 <= now) {
                road.pop_front();
                took = n;
                f.took(n, now);
                if now > 5000 {
                    worst = worst.max(at.saturating_sub(now));
                }
            }
            while f.open() {
                sent += PART;
                f.sent(PART as usize, now);
                free = now.max(free) + PART / rate;
                worst = worst.max(free - now);
                road.push_back((free + delay, sent));
            }
        }
        (worst, took)
    }

    #[test]
    fn slow_lines_stay_responsive_and_fast_lines_fill() {
        // 43 KB/sn ortak aktarıcı: bekleme iki saniyeyi geçmez, hat yine de dolu kalır.
        let (wait, took) = run(43, 80);
        assert!(wait < 2000 && took > 43 * 20_000 * 8 / 10, "{wait} {took}");
        // 16 MB/sn, 20 ms.
        let (_, took) = run(16_384, 20);
        assert!(took > 16_384 * 20_000 * 7 / 10, "{took}");
    }

    #[test]
    fn silent_or_lying_peers_are_harmless() {
        let f = Flow::default();
        f.sent(1 << 30, 0);
        assert!(f.open());
        f.start();
        f.sent(1 << 20, 0);
        assert!(!f.open());
        f.took(u64::MAX, 1);
        f.took(0, 2);
        assert!(f.open());
    }
}
