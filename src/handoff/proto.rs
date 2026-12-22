//! Handoff wire protocol: TLS-pinned framed messages over TCP and a small
//! UDP offer datagram that wakes the other PC's viewer.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc::UnboundedReceiver, watch},
};

pub const MAGIC: &[u8; 5] = b"LMHO1";
pub const OFFER_MAGIC: &str = "lm-handoff-1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Input {
    PointerMove { x: f32, y: f32 },
    PointerButton { button: u32, state: u8 },
    Scroll { dx: f32, dy: f32 },
    Key { code: u32, state: u8 },
}

#[derive(Clone)]
pub struct EncodedFrame {
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
}

pub enum Msg {
    Hello(Hello),
    Frame(EncodedFrame),
    Input(Input),
    Back,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub magic: String,
    pub port: u16,
    pub name: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

pub enum ViewerInput {
    Event(Input),
    Back,
}

pub struct ViewerFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum ViewerUpdate {
    Hello {
        name: String,
        title: String,
        width: u32,
        height: u32,
    },
    /// A new decoded frame is ready in the viewer's latest-frame slot.
    FrameReady,
    Status(String),
    Closed(Option<String>),
}

pub async fn write_msg<W: AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> Result<(), String> {
    log::debug!(
        "handoff write msg tag={}",
        match msg {
            Msg::Hello(_) => 1,
            Msg::Frame(_) => 2,
            Msg::Input(_) => 3,
            Msg::Back => 4,
        }
    );
    match msg {
        Msg::Hello(h) => {
            let data = serde_json::to_vec(h).map_err(|e| e.to_string())?;
            w.write_u8(1).await.map_err(|e| e.to_string())?;
            w.write_u32(data.len() as u32)
                .await
                .map_err(|e| e.to_string())?;
            w.write_all(&data).await.map_err(|e| e.to_string())?;
        }
        Msg::Frame(frame) => {
            w.write_u8(2).await.map_err(|e| e.to_string())?;
            w.write_u32(frame.width).await.map_err(|e| e.to_string())?;
            w.write_u32(frame.height).await.map_err(|e| e.to_string())?;
            w.write_u32(frame.jpeg.len() as u32)
                .await
                .map_err(|e| e.to_string())?;
            w.write_all(&frame.jpeg).await.map_err(|e| e.to_string())?;
        }
        Msg::Input(input) => {
            let data = serde_json::to_vec(input).map_err(|e| e.to_string())?;
            w.write_u8(3).await.map_err(|e| e.to_string())?;
            w.write_u32(data.len() as u32)
                .await
                .map_err(|e| e.to_string())?;
            w.write_all(&data).await.map_err(|e| e.to_string())?;
        }
        Msg::Back => {
            w.write_u8(4).await.map_err(|e| e.to_string())?;
        }
    }
    w.flush().await.map_err(|e| e.to_string())
}

/// Cancel-safe message reader: bytes stay buffered when a `select!` drops `next()`.
pub struct MsgStream<R> {
    r: R,
    buf: Vec<u8>,
}

impl<R: AsyncRead + Unpin> MsgStream<R> {
    pub fn new(r: R) -> Self {
        Self { r, buf: Vec::new() }
    }

    fn try_parse(&mut self) -> Result<Option<Msg>, String> {
        if self.buf.is_empty() {
            return Ok(None);
        }
        let tag = self.buf[0];
        match tag {
            4 => {
                self.buf.drain(..1);
                log::debug!("handoff read msg tag=4");
                Ok(Some(Msg::Back))
            }
            1 | 3 => {
                if self.buf.len() < 5 {
                    return Ok(None);
                }
                let len = u32::from_be_bytes(self.buf[1..5].try_into().unwrap()) as usize;
                if len > (1 << 20) {
                    return Err(format!("message too large: {len}"));
                }
                if self.buf.len() < 5 + len {
                    return Ok(None);
                }
                let data = self.buf[5..5 + len].to_vec();
                self.buf.drain(..5 + len);
                log::debug!("handoff read msg tag={tag}");
                if tag == 1 {
                    let h: Hello = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
                    Ok(Some(Msg::Hello(h)))
                } else {
                    let input: Input = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
                    Ok(Some(Msg::Input(input)))
                }
            }
            2 => {
                if self.buf.len() < 13 {
                    return Ok(None);
                }
                let width = u32::from_be_bytes(self.buf[1..5].try_into().unwrap());
                let height = u32::from_be_bytes(self.buf[5..9].try_into().unwrap());
                let len = u32::from_be_bytes(self.buf[9..13].try_into().unwrap()) as usize;
                if len > (64 << 20) {
                    return Err(format!("message too large: {len}"));
                }
                if self.buf.len() < 13 + len {
                    return Ok(None);
                }
                let jpeg = self.buf[13..13 + len].to_vec();
                self.buf.drain(..13 + len);
                log::debug!("handoff read msg tag=2");
                Ok(Some(Msg::Frame(EncodedFrame {
                    width,
                    height,
                    jpeg,
                })))
            }
            _ => Err(format!("unknown message tag {tag}")),
        }
    }

    pub async fn next(&mut self) -> Result<Msg, String> {
        loop {
            if let Some(msg) = self.try_parse()? {
                return Ok(msg);
            }
            let mut chunk = [0u8; 16 * 1024];
            let n = self.r.read(&mut chunk).await.map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("connection closed".into());
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

pub async fn server_magic<R, W>(reader: &mut R, writer: &mut W) -> Result<(), String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut got = [0u8; 5];
    reader
        .read_exact(&mut got)
        .await
        .map_err(|e| e.to_string())?;
    if &got != MAGIC {
        return Err("bad handoff magic".into());
    }
    writer.write_all(MAGIC).await.map_err(|e| e.to_string())?;
    writer.flush().await.map_err(|e| e.to_string())
}

pub async fn client_magic<R, W>(reader: &mut R, writer: &mut W) -> Result<(), String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    log::debug!("handoff client magic send");
    writer.write_all(MAGIC).await.map_err(|e| e.to_string())?;
    writer.flush().await.map_err(|e| e.to_string())?;
    let mut got = [0u8; 5];
    reader
        .read_exact(&mut got)
        .await
        .map_err(|e| e.to_string())?;
    log::debug!(
        "handoff client magic got {:?}",
        String::from_utf8_lossy(&got)
    );
    if &got != MAGIC {
        return Err("bad handoff magic".into());
    }
    Ok(())
}

pub async fn write_hello<W: AsyncWrite + Unpin>(w: &mut W, hello: &Hello) -> Result<(), String> {
    write_msg(w, &Msg::Hello(hello.clone())).await
}

/// Source side session: send the latest frame, inject received input, stop on Back.
pub async fn run_source<R, W, F>(
    reader: &mut R,
    writer: &mut W,
    hello: Hello,
    mut frames: watch::Receiver<Option<Arc<EncodedFrame>>>,
    mut on_input: F,
) -> Result<(), String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    F: FnMut(Input) -> Result<(), String>,
{
    write_hello(writer, &hello).await?;
    let mut msgs = MsgStream::new(reader);
    // send the first encoded frame quickly if one is already ready
    let first = frames.borrow_and_update().clone();
    if let Some(frame) = first {
        write_msg(writer, &Msg::Frame((*frame).clone())).await?;
    }
    loop {
        tokio::select! {
            changed = frames.changed() => {
                if changed.is_err() { break; }
                let frame = frames.borrow_and_update().clone();
                if let Some(frame) = frame {
                    write_msg(writer, &Msg::Frame((*frame).clone())).await?;
                }
            }
            msg = msgs.next() => {
                match msg {
                    Ok(Msg::Input(input)) => on_input(input)?,
                    Ok(Msg::Back) => break,
                    Ok(_) => {}
                    Err(e) => { log::debug!("handoff viewer read: {e}"); break; }
                }
            }
        }
    }
    Ok(())
}

/// Write one viewer input to the source. A burst of queued pointer moves is
/// merged so only the newest position goes on the wire. Returns `Ok(true)`
/// when the viewer asked to send the window back.
pub async fn write_viewer_input<W: AsyncWrite + Unpin>(
    writer: &mut W,
    first: ViewerInput,
    inputs: &mut UnboundedReceiver<ViewerInput>,
) -> Result<bool, String> {
    let mut ev = match first {
        ViewerInput::Back => {
            let _ = write_msg(writer, &Msg::Back).await;
            return Ok(true);
        }
        ViewerInput::Event(ev) => ev,
    };
    let mut deferred = None;
    if matches!(&ev, Input::PointerMove { .. }) {
        for _ in 0..64 {
            match inputs.try_recv() {
                Ok(ViewerInput::Event(next @ Input::PointerMove { .. })) => ev = next,
                Ok(other) => {
                    deferred = Some(other);
                    break;
                }
                Err(_) => break,
            }
        }
    }
    write_msg(writer, &Msg::Input(ev)).await?;
    if let Some(other) = deferred {
        match other {
            ViewerInput::Back => {
                let _ = write_msg(writer, &Msg::Back).await;
                return Ok(true);
            }
            ViewerInput::Event(ev) => {
                write_msg(writer, &Msg::Input(ev)).await?;
            }
        }
    }
    Ok(false)
}

/// Viewer network loop: decode frames into the latest-frame slot and push
/// input/back to the source. Returns `Ok(true)` when the user closed the
/// viewer or pressed Send back, `Ok(false)` when the source ended the
/// session, and `Err` on a link error so the caller can try to reconnect.
pub async fn run_viewer<R, W>(
    reader: &mut R,
    writer: &mut W,
    inputs: &mut UnboundedReceiver<ViewerInput>,
    updates: &std::sync::mpsc::Sender<ViewerUpdate>,
    latest_frame: &std::sync::Mutex<Option<ViewerFrame>>,
) -> Result<bool, String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    enum Step {
        Msg(Result<Msg, String>),
        Input(Option<ViewerInput>),
    }
    let mut msgs = MsgStream::new(reader);
    loop {
        let step = tokio::select! {
            msg = msgs.next() => Step::Msg(msg),
            input = inputs.recv() => Step::Input(input),
        };
        match step {
            Step::Msg(msg) => match msg {
                Ok(Msg::Hello(h)) => {
                    let _ = updates.send(ViewerUpdate::Hello {
                        name: h.name,
                        title: h.title,
                        width: h.width,
                        height: h.height,
                    });
                }
                Ok(Msg::Frame(frame)) => {
                    // Skip decode while the UI has not painted the previous
                    // frame; the next frame replaces it without a backlog.
                    if latest_frame.lock().map(|s| s.is_some()).unwrap_or(true) {
                        continue;
                    }
                    match image::load_from_memory_with_format(&frame.jpeg, image::ImageFormat::Jpeg)
                    {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let (w, h) = (rgba.width(), rgba.height());
                            match latest_frame.lock() {
                                Ok(mut slot) => {
                                    *slot = Some(ViewerFrame {
                                        width: w,
                                        height: h,
                                        rgba: rgba.into_raw(),
                                    });
                                }
                                Err(_) => return Ok(true),
                            }
                            if updates.send(ViewerUpdate::FrameReady).is_err() {
                                return Ok(true);
                            }
                        }
                        Err(e) => log::warn!("handoff jpeg decode: {e}"),
                    }
                }
                Ok(Msg::Back) => return Ok(false),
                Ok(_) => {}
                Err(e) => return Err(e),
            },
            Step::Input(Some(first)) => {
                if write_viewer_input(writer, first, inputs).await? {
                    return Ok(true);
                }
            }
            Step::Input(None) => {
                let _ = write_msg(writer, &Msg::Back).await;
                return Ok(true);
            }
        }
    }
}
