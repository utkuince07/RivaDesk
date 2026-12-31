//! Sorun bildirme penceresi.
use super::theme::*;
use super::App;
use crate::host::RelayStatus;
use crate::report;
use eframe::egui;

#[derive(Default)]
pub struct Dialog {
    /// Gösterilen metin; boşsa pencere kapalı.
    text: Option<String>,
}

impl App {
    pub(super) fn open_report(&mut self) {
        let (relay, direct, log) = {
            let s = self.host.state.lock().unwrap();
            let relay = match &s.relay {
                RelayStatus::Online(_) => "çevrimiçi".to_string(),
                RelayStatus::Connecting => "bağlanıyor".into(),
                RelayStatus::Failed(e) => e.clone(),
                RelayStatus::Off => "kapalı".into(),
            };
            let direct = match &s.direct {
                _ if !self.cfg.direct => "kapalı".to_string(),
                Ok(_) => "açık".into(),
                Err(e) => e.clone(),
            };
            let log: Vec<String> = s.log.iter().rev().take(12).rev().map(|l| l.text.clone()).collect();
            (relay, direct, log.join("\n"))
        };
        let mut names: Vec<String> = self.cfg.history.iter().flat_map(|r| [r.name.clone(), r.alias.clone()]).collect();
        names.push(crate::proto::device_name());
        if let Some(u) = dirs::home_dir().and_then(|h| Some(h.file_name()?.to_str()?.to_string())) {
            names.push(u);
        }
        if let Some(a) = &self.host.state.lock().unwrap().active {
            names.push(a.name.clone());
        }
        #[cfg(windows)]
        let installed = if crate::setup::installed() { " (kurulu)" } else { "" };
        #[cfg(not(windows))]
        let installed = if std::env::var_os("APPIMAGE").is_some() { " (AppImage)" } else { "" };
        let lines = [
            ("Riva Desk", format!("{}{installed}, {}", crate::update::CURRENT, std::env::consts::ARCH)),
            ("Sistem", crate::platform::system()),
            ("Çizici", std::env::var(super::RENDERER).unwrap_or_else(|_| "wgpu".into())),
            ("Riva Desk ağı", if self.cfg.relay.is_empty() { relay } else { format!("kendi aktarıcısı, {relay}") }),
            ("IP ile bağlantı", direct),
            ("Görüntü", format!("{:?}, sınır {}, {} kare/sn", self.cfg.quality, self.cfg.limit, self.cfg.rate)),
            ("Son hata", self.last_error.clone().unwrap_or_default()),
            ("Son olaylar", log),
            ("Çökme kaydı", report::last_crash().unwrap_or_default()),
        ];
        self.report.text = Some(report::body(&lines, &names));
    }

    pub(super) fn report_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.report.text.clone() else { return };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("sorun")).show(ctx, |ui| {
            egui::Frame::new().inner_margin(14).show(ui, |ui| {
                ui.set_width(500.0f32.min(ctx.content_rect().width() - 80.0));
                heading(ui, "Sorun bildir");
                muted(ui, "Yalnızca aşağıdakiler gönderilir. İsterseniz düzeltin ya da silin; GitHub'da herkes görebilir.");
                ui.add_space(6.0);
                let h = (ctx.content_rect().height() - 300.0).clamp(90.0, 300.0);
                egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut text).font(body(13.0)).desired_width(f32::INFINITY).desired_rows(8));
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 16.0) / 3.0;
                    close = button(ui, Kind::Plain, None, "Kapat", Some(w)).clicked();
                    if button(ui, Kind::Plain, Some(icon::COPY), "Kopyala", Some(w)).clicked() {
                        self.copy(ui, &text, "Bilgiler");
                    }
                    if button(ui, Kind::Primary, Some(icon::GLOBE), "GitHub'da aç", Some(w)).clicked() {
                        let ask = tr("Ne yapıyordunuz, ne oldu?");
                        let url = report::link(&tr("Sorun:"), &format!("{ask}\n\n\n```\n{text}\n```"));
                        crate::platform::open(url.as_ref());
                    }
                });
            });
        });
        self.report.text = (!close && !modal.should_close()).then_some(text);
    }
}
