//! Paylaşılan ekranın üstündeki katman: bağlananın çizdiği çizgiler ve monitörü karartma.
use crate::host::{OnEscape, Overlay};
use anyhow::Result;
use std::time::{Duration, Instant};

/// Çizgi, son noktasından bu kadar sonra silinir.
const FADE: Duration = Duration::from_secs(6);
const MAX_STROKES: usize = 200;
const MAX_STROKE: usize = 20_000;

struct Stroke {
    points: Vec<(i32, i32)>,
    last: Instant,
}

#[derive(Default)]
struct Strokes(Vec<Stroke>);

impl Strokes {
    /// Yeni eklenen parçayı, öncekiyle birleştiği noktadan başlayarak döndürür.
    fn add(&mut self, begin: bool, points: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
        let full = self.0.last().is_none_or(|s| s.points.len() > MAX_STROKE);
        let mut part = vec![];
        if begin || full {
            if self.0.len() >= MAX_STROKES {
                self.0.remove(0);
            }
            self.0.push(Stroke { points: vec![], last: Instant::now() });
        }
        let s = self.0.last_mut().expect("yukarıda eklendi");
        part.extend(s.points.last());
        part.extend(&points);
        s.points.extend(points);
        s.last = Instant::now();
        part
    }

    /// Süresi dolanları siler; silinen olduysa `true`.
    fn fade(&mut self) -> bool {
        let n = self.0.len();
        self.0.retain(|s| s.last.elapsed() < FADE);
        n != self.0.len()
    }

    /// Sıradaki silmeye kalan süre.
    #[cfg(target_os = "linux")]
    fn next(&self) -> Option<Duration> {
        self.0.iter().map(|s| FADE.saturating_sub(s.last.elapsed())).min()
    }
}

#[cfg(target_os = "linux")]
pub use linux::{blank_helper, open};
#[cfg(target_os = "macos")]
pub use macos::open;
#[cfg(windows)]
pub use windows_::open;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use anyhow::{bail, ensure, Context};
    use std::io::{Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    use xcb::{randr, shape, x};

    #[derive(Default)]
    struct Layer {
        pen: Option<Sender<(bool, Vec<(i32, i32)>)>>,
        dark: Option<Dark>,
    }

    pub fn open(_: OnEscape) -> Result<Box<dyn Overlay + Send>> {
        ensure!(!crate::wayland::active(), "Wayland oturumunda desteklenmiyor, X11 oturumu açın");
        Ok(Box::<Layer>::default())
    }

    impl Overlay for Layer {
        fn draw(&mut self, begin: bool, points: Vec<(i32, i32)>) -> Result<()> {
            if self.pen.is_none() {
                let (tx, rx) = channel();
                let mut pen = Pen::open()?;
                std::thread::spawn(move || {
                    let run = || -> Result<()> {
                        loop {
                            let wait = pen.strokes.next().unwrap_or(Duration::from_secs(3600));
                            match rx.recv_timeout(wait) {
                                Ok((begin, points)) => pen.add(begin, points)?,
                                Err(RecvTimeoutError::Timeout) => {}
                                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                            }
                            if pen.strokes.fade() {
                                pen.redraw()?;
                            }
                        }
                    };
                    if let Err(e) = { run }() {
                        eprintln!("çizim: {e:#}");
                    }
                });
                self.pen = Some(tx);
            }
            if self.pen.as_ref().is_some_and(|p| p.send((begin, points)).is_err()) {
                self.pen = None;
                bail!("pencere açılamadı");
            }
            Ok(())
        }

        fn blank(&mut self, on: bool) -> Result<()> {
            if !on {
                self.dark = None;
            } else if self.dark.as_mut().is_none_or(|d| !d.alive()) {
                self.dark = Some(Dark::new()?);
            }
            Ok(())
        }
    }

    /// Bütün masaüstünü kaplayan, yalnızca çizgilerin biçiminde olan pencere. Saydamlık gerekmez,
    /// tıklamalar altına geçer.
    struct Pen {
        conn: xcb::Connection,
        window: x::Window,
        width: i32,
        strokes: Strokes,
        shown: bool,
    }

    impl Pen {
        fn open() -> Result<Self> {
            let (conn, n) = xcb::Connection::connect_with_extensions(None, &[xcb::Extension::Shape], &[])?;
            let s = conn.get_setup().roots().nth(n as usize).context("ekran yok")?;
            let (root, w, h, visual) = (s.root(), s.width_in_pixels(), s.height_in_pixels(), s.root_visual());
            let map = s.default_colormap();
            let c = conn.send_request(&x::AllocColor { cmap: map, red: 0xff00, green: 0x2d00, blue: 0x3a00 });
            let red = conn.wait_for_reply(c)?.pixel();
            let window = conn.generate_id();
            conn.send_and_check_request(&x::CreateWindow {
                depth: x::COPY_FROM_PARENT as u8,
                wid: window,
                parent: root,
                x: 0,
                y: 0,
                width: w,
                height: h,
                border_width: 0,
                class: x::WindowClass::InputOutput,
                visual,
                value_list: &[x::Cw::BackPixel(red), x::Cw::OverrideRedirect(true)],
            })?;
            let me = Self { conn, window, width: (h as i32 / 220).max(4), strokes: Strokes::default(), shown: false };
            me.shape(shape::So::Set, shape::Sk::Input, &[])?;
            Ok(me)
        }

        fn shape(&self, op: shape::So, kind: shape::Sk, r: &[x::Rectangle]) -> Result<()> {
            self.conn.send_and_check_request(&shape::Rectangles {
                operation: op,
                destination_kind: kind,
                ordering: x::ClipOrdering::Unsorted,
                destination_window: self.window,
                x_offset: 0,
                y_offset: 0,
                rectangles: r,
            })?;
            Ok(())
        }

        fn add(&mut self, begin: bool, points: Vec<(i32, i32)>) -> Result<()> {
            let part = self.strokes.add(begin, points);
            let op = if self.shown { shape::So::Union } else { shape::So::Set };
            self.put(op, &part)?;
            if !self.shown {
                self.conn.send_request(&x::MapWindow { window: self.window });
                self.shown = true;
            }
            let top = x::ConfigWindow::StackMode(x::StackMode::Above);
            self.conn.send_request(&x::ConfigureWindow { window: self.window, value_list: &[top] });
            Ok(self.conn.flush()?)
        }

        fn put(&self, mut op: shape::So, line: &[(i32, i32)]) -> Result<()> {
            for part in stamps(line, self.width).chunks(8000) {
                self.shape(op, shape::Sk::Bounding, part)?;
                op = shape::So::Union;
            }
            Ok(())
        }

        fn redraw(&mut self) -> Result<()> {
            if self.strokes.0.is_empty() {
                self.conn.send_request(&x::UnmapWindow { window: self.window });
                self.shown = false;
            }
            let mut op = shape::So::Set;
            for s in &self.strokes.0 {
                self.put(op, &s.points)?;
                op = shape::So::Union;
            }
            Ok(self.conn.flush()?)
        }
    }

    /// Çizgiyi yuvarlak uçlu damgalara böler.
    pub(super) fn stamps(line: &[(i32, i32)], width: i32) -> Vec<x::Rectangle> {
        let (r, c) = (width / 2, (width / 4).max(1));
        let mut out = vec![];
        let mut dot = |(x0, y0): (i32, i32)| {
            for (dx, dy) in [(r, r - c), (r - c, r)] {
                let clamp = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                out.push(x::Rectangle {
                    x: clamp(x0 - dx),
                    y: clamp(y0 - dy),
                    width: (2 * dx + 1) as u16,
                    height: (2 * dy + 1) as u16,
                });
            }
        };
        if let [p] = line {
            dot(*p);
        }
        for w in line.windows(2) {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            let n = (bx - ax).abs().max((by - ay).abs()).max(1);
            let step = c.max(1);
            for i in (0..n).step_by(step as usize).chain([n]) {
                dot((ax + (bx - ax) * i / n, ay + (by - ay) * i / n));
            }
        }
        out
    }

    /// Ekran kartının renk eğrisini sıfırlar: monitör kararır, yakalanan görüntü değişmez. Program
    /// çökse de ekran karanlık kalmasın diye ayrı süreç yapar; girdisi kapanınca geri açar.
    struct Dark(Child);

    impl Dark {
        fn new() -> Result<Self> {
            let mut c = Command::new(std::env::current_exe()?)
                .arg("blank")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let mut said = String::new();
            let mut byte = [0];
            let mut out = c.stdout.take().context("çıktı yok")?;
            while out.read(&mut byte)? == 1 && byte[0] != b'\n' {
                said.push(byte[0] as char);
            }
            if said != "ok" {
                let _ = c.wait();
                bail!("bu ekran kartı desteklemiyor");
            }
            Ok(Self(c))
        }

        fn alive(&mut self) -> bool {
            matches!(self.0.try_wait(), Ok(None))
        }
    }

    impl Drop for Dark {
        fn drop(&mut self) {
            drop(self.0.stdin.take());
            let _ = self.0.wait();
        }
    }

    pub fn blank_helper() -> Result<()> {
        // Terminalden ya da oturum kapanışından gelen sinyal ekranı karanlıkta bırakmasın.
        // GÜVENLİK: yalnızca sabit alan çağrılar.
        unsafe {
            for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                libc::signal(s, libc::SIG_IGN);
            }
        }
        let (conn, n) = xcb::Connection::connect_with_extensions(None, &[xcb::Extension::RandR], &[])?;
        let root = conn.get_setup().roots().nth(n as usize).context("ekran yok")?.root();
        let c = conn.send_request(&randr::GetScreenResourcesCurrent { window: root });
        let mut old = vec![];
        for &crtc in conn.wait_for_reply(c)?.crtcs() {
            let c = conn.send_request(&randr::GetCrtcGamma { crtc });
            let g = conn.wait_for_reply(c)?;
            let n = g.red().len();
            if n == 0 {
                continue;
            }
            let mut all = [g.red().to_vec(), g.green().to_vec(), g.blue().to_vec()];
            // Zaten kapkaraysa öyle geri bırakılmaz.
            if all.iter().flatten().all(|v| *v == 0) {
                let line: Vec<u16> = (0..n).map(|i| (i * 65535 / (n - 1).max(1)) as u16).collect();
                all = [line.clone(), line.clone(), line];
            }
            let [r, g, b] = all;
            old.push((crtc, r, g, b));
        }
        ensure!(!old.is_empty(), "renk eğrisi yok");
        let set = |dark: bool| -> Result<()> {
            for (crtc, r, g, b) in &old {
                let zero = vec![0; r.len()];
                let (red, green, blue) = if dark { (&zero, &zero, &zero) } else { (r, g, b) };
                conn.send_and_check_request(&randr::SetCrtcGamma { crtc: *crtc, red, green, blue })?;
            }
            Ok(())
        };
        set(true)?;
        println!("ok");
        std::io::stdout().flush()?;
        let (tx, rx) = channel::<()>();
        std::thread::spawn(move || {
            let _ = std::io::stdin().read_to_end(&mut vec![]);
            drop(tx);
        });
        // Gece ışığı gibi ayarlar eğriyi geri yükleyebilir.
        while rx.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
            let _ = set(true);
        }
        set(false)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use anyhow::{bail, ensure};
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetActiveDisplayList(max: u32, list: *mut u32, n: *mut u32) -> i32;
        #[allow(clippy::too_many_arguments)]
        fn CGSetDisplayTransferByFormula(
            display: u32, r0: f32, r1: f32, rg: f32, g0: f32, g1: f32, gg: f32, b0: f32, b1: f32, bg: f32,
        ) -> i32;
        fn CGDisplayRestoreColorSyncSettings();
    }

    #[derive(Default)]
    struct Layer(Option<Sender<()>>);

    pub fn open(_: OnEscape) -> Result<Box<dyn Overlay + Send>> {
        Ok(Box::<Layer>::default())
    }

    /// Yalnızca monitöre giden renk eğrisi sıfırlanır; program kapanırsa sistem kendisi geri yükler.
    fn darken() -> bool {
        let (mut list, mut n) = ([0u32; 16], 0);
        // GÜVENLİK: dizi 16 öğelik, sistem `n` kadarını yazar.
        unsafe {
            CGGetActiveDisplayList(16, list.as_mut_ptr(), &mut n) == 0
                && n > 0
                && list[..n as usize]
                    .iter()
                    .all(|d| CGSetDisplayTransferByFormula(*d, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0) == 0)
        }
    }

    impl Overlay for Layer {
        fn draw(&mut self, _: bool, _: Vec<(i32, i32)>) -> Result<()> {
            let _ = Strokes::default;
            bail!("karşı bilgisayar Mac, orada henüz desteklenmiyor")
        }

        fn blank(&mut self, on: bool) -> Result<()> {
            if !on {
                self.0 = None;
                return Ok(());
            }
            if self.0.is_none() {
                ensure!(darken(), "işletim sistemi izin vermedi");
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    while rx.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
                        darken();
                    }
                    // GÜVENLİK: parametresiz.
                    unsafe { CGDisplayRestoreColorSyncSettings() };
                });
                self.0 = Some(tx);
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
mod windows_ {
    use super::*;
    use anyhow::{bail, Context};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use windows::core::w;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    enum Cmd {
        Draw(bool, Vec<(i32, i32)>),
        Blank(bool, Sender<Result<()>>),
    }

    struct Layer {
        tx: Sender<Cmd>,
        thread: u32,
    }

    /// Pencereler tek iş parçacığında açılır, çizilir ve kapanır.
    pub fn open(escape: OnEscape) -> Result<Box<dyn Overlay + Send>> {
        let (tx, rx) = channel();
        let (id_tx, id_rx) = channel();
        std::thread::spawn(move || {
            // GÜVENLİK: Win32 pencere çağrıları; bütün tutamaçlar bu iş parçacığında açılır ve kapanır.
            unsafe {
                // Mesaj kuyruğu, kimlik verilmeden önce var olsun.
                let mut m = MSG::default();
                let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
                let _ = id_tx.send(GetCurrentThreadId());
                run(rx, escape);
            }
        });
        Ok(Box::new(Layer { tx, thread: id_rx.recv()? }))
    }

    impl Layer {
        fn wake(&self) {
            // GÜVENLİK: yalnızca mesaj bırakır; iş parçacığı bittiyse zararsızca başarısız olur.
            let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        }
    }

    impl Overlay for Layer {
        fn draw(&mut self, begin: bool, points: Vec<(i32, i32)>) -> Result<()> {
            self.tx.send(Cmd::Draw(begin, points)).ok().context("pencere açılamadı")?;
            self.wake();
            Ok(())
        }

        fn blank(&mut self, on: bool) -> Result<()> {
            let (tx, rx) = channel();
            self.tx.send(Cmd::Blank(on, tx)).ok().context("pencere açılamadı")?;
            self.wake();
            rx.recv_timeout(Duration::from_secs(3)).context("pencere yanıt vermedi")?
        }
    }

    impl Drop for Layer {
        fn drop(&mut self) {
            let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }

    thread_local! {
        /// Çizim penceresinin çizdikleri: konumlar pencereye göre.
        static LINES: RefCell<Strokes> = RefCell::default();
        static LAST: RefCell<Vec<Instant>> = const { RefCell::new(vec![]) };
    }
    /// Kancaların haber verdiği iş parçacığı.
    static HOOKED: AtomicU32 = AtomicU32::new(0);
    const ESCAPE: u32 = WM_APP + 1;
    const RED: COLORREF = COLORREF(0x003a2dff);
    const TICK: usize = 1;

    unsafe fn run(rx: Receiver<Cmd>, escape: OnEscape) {
        let mut pen: Option<HWND> = None;
        let mut dark: Option<Dark> = None;
        SetTimer(None, TICK, 250, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.hwnd.0.is_null() && m.message == ESCAPE {
                // Önce kilitlenir ki masaüstü bir an bile görünmesin.
                escape();
                std::thread::sleep(Duration::from_millis(400));
                dark = None;
            }
            while let Ok(c) = rx.try_recv() {
                match c {
                    Cmd::Draw(begin, points) => {
                        let (x, y, _, h) = desktop();
                        if pen.is_none() {
                            pen = window(w!("RivaDeskCizim"), draw_proc, LWA_COLORKEY).ok();
                        }
                        let Some(hwnd) = pen else { continue };
                        let points = points.into_iter().map(|p| (p.0 - x, p.1 - y)).collect();
                        let part = LINES.with_borrow_mut(|l| l.add(begin, points));
                        let dc = GetDC(Some(hwnd));
                        polyline(dc, &part, h);
                        ReleaseDC(Some(hwnd), dc);
                        raise(hwnd);
                    }
                    Cmd::Blank(false, r) => {
                        dark = None;
                        let _ = r.send(Ok(()));
                    }
                    Cmd::Blank(true, r) => {
                        let mut out = Ok(());
                        if dark.is_none() {
                            match Dark::new() {
                                Ok(d) => dark = Some(d),
                                Err(e) => out = Err(e),
                            }
                        }
                        let _ = r.send(out);
                    }
                }
            }
            if m.hwnd.0.is_null() && m.message == WM_TIMER {
                if LINES.with_borrow_mut(|l| l.fade()) {
                    if let Some(h) = pen {
                        if LINES.with_borrow(|l| l.0.is_empty()) {
                            let _ = DestroyWindow(h);
                            pen = None;
                        } else {
                            let _ = InvalidateRect(Some(h), None, true);
                        }
                    }
                }
                if let Some(d) = &dark {
                    raise(d.hwnd);
                }
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Some(h) = pen {
            let _ = DestroyWindow(h);
        }
    }

    unsafe fn desktop() -> (i32, i32, i32, i32) {
        let m = |i| GetSystemMetrics(i);
        (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN))
    }

    unsafe fn raise(h: HWND) {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW);
    }

    type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

    /// Bütün masaüstünü kaplayan, tıklamaları altına geçiren pencere.
    unsafe fn window(class: windows::core::PCWSTR, proc_: Proc, how: LAYERED_WINDOW_ATTRIBUTES_FLAGS) -> Result<HWND> {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        // Sınıf daha önce kaydedildiyse aynısı kullanılır.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: inst,
            lpszClassName: class,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        });
        let (x, y, w, h) = desktop();
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let hwnd = CreateWindowExW(style, class, w!("Riva Desk"), WS_POPUP, x, y, w, h, None, None, Some(inst), None)?;
        if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, how) {
            let _ = DestroyWindow(hwnd);
            bail!(e);
        }
        if how == LWA_COLORKEY {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
        }
        Ok(hwnd)
    }

    unsafe fn polyline(dc: HDC, line: &[(i32, i32)], height: i32) {
        let pen = CreatePen(PS_SOLID, (height / 220).max(4), RED);
        let old = SelectObject(dc, pen.into());
        let mut pts: Vec<POINT> = line.iter().map(|p| POINT { x: p.0, y: p.1 }).collect();
        // Tek nokta da görünsün.
        if let [p] = pts[..] {
            pts.push(POINT { x: p.x + 1, y: p.y });
        }
        if pts.len() > 1 {
            let _ = Polyline(dc, &pts);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(pen.into());
    }

    unsafe extern "system" fn draw_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let height = desktop().3;
            LINES.with_borrow(|l| l.0.iter().for_each(|s| polyline(dc, &s.points, height)));
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, msg, wp, lp)
    }

    unsafe extern "system" fn dark_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            SetTextColor(dc, COLORREF(0x00b0a090));
            SetBkMode(dc, TRANSPARENT);
            // Yazı ana ekranın ortasında durur.
            let (x, y, ..) = desktop();
            let mut r = RECT { left: -x, top: -y, right: -x + GetSystemMetrics(SM_CXSCREEN), bottom: -y + GetSystemMetrics(SM_CYSCREEN) };
            let text = crate::dil::t("Riva Desk: bu bilgisayar uzaktan kullanılıyor.\nBağlantıyı kesip bilgisayarı kilitlemek için Esc tuşuna üç kez basın.");
            let mut text: Vec<u16> = text.encode_utf16().collect();
            let font = CreateFontW(26, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let old = SelectObject(dc, font.into());
            let mut need = r;
            let lines = DrawTextW(dc, &mut text, &mut need, DT_CALCRECT | DT_CENTER);
            r.top += (r.bottom - r.top - lines) / 2;
            DrawTextW(dc, &mut text, &mut r, DT_CENTER);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, msg, wp, lp)
    }

    /// Yakalanan görüntüde yer almayan siyah pencere. Bu bilgisayarın kendi faresi ve klavyesi de
    /// durur; uzaktan gelen girdi çalışmayı sürdürür.
    struct Dark {
        hwnd: HWND,
        hooks: Vec<HHOOK>,
    }

    impl Dark {
        unsafe fn new() -> Result<Self> {
            let hwnd = window(w!("RivaDeskKaranlik"), dark_proc, LWA_ALPHA)?;
            let mut me = Self { hwnd, hooks: vec![] };
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)
                .context("Windows 10'un 2004 ya da daha yeni bir sürümü gerekir")?;
            // Eski sürümler isteği kabul edip pencereyi görüntüde simsiyah bırakabilir.
            let mut got = 0;
            GetWindowDisplayAffinity(hwnd, &mut got)?;
            if got != WDA_EXCLUDEFROMCAPTURE.0 {
                bail!("Windows 10'un 2004 ya da daha yeni bir sürümü gerekir");
            }
            HOOKED.store(GetCurrentThreadId(), SeqCst);
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            me.hooks.push(SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(inst), 0)?);
            me.hooks.push(SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(inst), 0)?);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
            Ok(me)
        }
    }

    impl Drop for Dark {
        fn drop(&mut self) {
            // GÜVENLİK: tutamaçlar `new` içinde, aynı iş parçacığında açıldı.
            unsafe {
                for h in self.hooks.drain(..) {
                    let _ = UnhookWindowsHookEx(h);
                }
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            if !k.flags.contains(LLKHF_INJECTED) {
                const ESC: u32 = 0x1b;
                if k.vkCode == ESC && wp.0 as u32 == WM_KEYDOWN {
                    let three = LAST.with_borrow_mut(|l| {
                        l.retain(|t| t.elapsed() < Duration::from_secs(2));
                        l.push(Instant::now());
                        l.len() >= 3
                    });
                    if three {
                        let _ = PostThreadMessageW(HOOKED.load(SeqCst), ESCAPE, WPARAM(0), LPARAM(0));
                    }
                }
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }

    unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && (*(lp.0 as *const MSLLHOOKSTRUCT)).flags & LLMHF_INJECTED == 0 {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_join_and_fade() {
        let mut s = Strokes::default();
        assert_eq!(s.add(false, vec![(1, 1)]), [(1, 1)]);
        assert_eq!(s.add(false, vec![(5, 5)]), [(1, 1), (5, 5)]);
        assert_eq!(s.add(true, vec![(9, 9)]), [(9, 9)]);
        assert!(!s.fade());
        s.0[0].last -= FADE;
        assert!(s.fade());
        assert_eq!(s.0.len(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stamps_cover_both_ends() {
        let r = linux::stamps(&[(10, 10), (30, 10)], 6);
        let has = |x: i16, y: i16| r.iter().any(|r| x >= r.x && x < r.x + r.width as i16 && y >= r.y && y < r.y + r.height as i16);
        assert!(has(10, 10) && has(20, 10) && has(30, 12) && !has(20, 16));
    }
}
