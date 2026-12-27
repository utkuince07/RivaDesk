//! WebRTC veri kanalını bayt akışına çevirir.
use js_sys::{ArrayBuffer, Uint8Array};
use std::rc::Rc;
use tokio::io::{split, AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::{mpsc, Notify};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{MessageEvent, RtcDataChannel, RtcDataChannelState};

const PIECE: usize = 16 * 1024;
const BACKLOG: u32 = 256 * 1024;

pub fn open(ch: RtcDataChannel) -> DuplexStream {
    let (theirs, ours) = tokio::io::duplex(64 * 1024);
    let (mut r, mut w) = split(ours);
    ch.set_buffered_amount_low_threshold(BACKLOG / 2);

    let (tx, mut rx) = mpsc::unbounded_channel::<Option<Vec<u8>>>();
    let room = Rc::new(Notify::new());
    let end = tx.clone();
    let on_data = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        if let Ok(b) = e.data().dyn_into::<ArrayBuffer>() {
            let _ = tx.send(Some(Uint8Array::new(&b).to_vec()));
        }
    });
    let wake = room.clone();
    let on_close = Closure::<dyn FnMut()>::new(move || {
        let _ = end.send(None);
        wake.notify_one();
    });
    let wake = room.clone();
    let on_low = Closure::<dyn FnMut()>::new(move || wake.notify_one());
    ch.set_onmessage(Some(on_data.as_ref().unchecked_ref()));
    ch.set_onclose(Some(on_close.as_ref().unchecked_ref()));
    ch.set_onbufferedamountlow(Some(on_low.as_ref().unchecked_ref()));

    // Gelen veri; kanal kapanınca okuyan taraf akışın sonunu görür.
    spawn_local(async move {
        while let Some(Some(d)) = rx.recv().await {
            if w.write_all(&d).await.is_err() {
                break;
            }
        }
        let _ = w.shutdown().await;
    });
    spawn_local(async move {
        let mut buf = vec![0u8; PIECE];
        while let Ok(n @ 1..) = r.read(&mut buf).await {
            while ch.buffered_amount() > BACKLOG && ch.ready_state() == RtcDataChannelState::Open {
                room.notified().await;
            }
            if ch.send_with_u8_array(&buf[..n]).is_err() {
                break;
            }
        }
        ch.set_onmessage(None);
        ch.set_onclose(None);
        ch.set_onbufferedamountlow(None);
        ch.close();
        drop((on_data, on_close, on_low));
    });
    theirs
}
