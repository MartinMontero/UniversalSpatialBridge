//! Layer 0 "universal OS drop": put the cutout on the system clipboard, then send the
//! paste shortcut to the app in front. Works with any app that accepts a pasted image
//! (Figma, Notion, Slack, Keynote, PowerPoint, Google Slides, ...), no plugin needed.
//!
//! The clipboard and the synthetic keyboard live on one dedicated OS thread, because
//! neither handle is safe to move between threads on every platform, and because on
//! Linux the clipboard contents are served by whoever owns them, so the owner must
//! stay alive after the call returns.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DropResult {
    /// On the clipboard and the paste shortcut was sent.
    Pasted,
    /// On the clipboard only.
    Copied,
}

#[derive(Debug, Clone, Copy)]
pub struct DecodedSize {
    pub width: u32,
    pub height: u32,
}

/// A point to click before pasting, in global physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClickAt {
    pub x: i32,
    pub y: i32,
    /// Scale factor of the monitor under the point.
    pub scale: f64,
}

/// Where cutouts go. The real implementation is [`SystemSink`]; tests use their own.
pub trait DropSink: Send + Sync + 'static {
    /// Puts the image on the clipboard; if `auto_paste`, clicks at `at` (when given)
    /// to focus that spot, then sends the paste shortcut.
    fn deliver(&self, rgba: Rgba, auto_paste: bool, at: Option<ClickAt>) -> Result<DropResult, Error>;
}

/// A decoded image, 8-bit RGBA, row-major.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decodes PNG bytes, refusing anything that is not a PNG.
pub fn decode_png(bytes: &[u8]) -> Result<Rgba, Error> {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIG) {
        return Err(Error::NotPng);
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|_| Error::NotPng)?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Ok(Rgba {
        width,
        height,
        pixels: img.into_raw(),
    })
}

type Job = (Rgba, bool, Option<ClickAt>, mpsc::Sender<Result<DropResult, Error>>);

pub struct SystemSink {
    tx: mpsc::Sender<Job>,
}

impl SystemSink {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("usb-clipboard".into())
            .spawn(move || worker(rx))
            .expect("spawn clipboard thread");
        Self { tx }
    }
}

impl Default for SystemSink {
    fn default() -> Self {
        Self::new()
    }
}

impl DropSink for SystemSink {
    fn deliver(&self, rgba: Rgba, auto_paste: bool, at: Option<ClickAt>) -> Result<DropResult, Error> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send((rgba, auto_paste, at, reply_tx))
            .map_err(|_| Error::Clipboard("clipboard thread stopped".into()))?;
        reply_rx
            .recv()
            .map_err(|_| Error::Clipboard("clipboard thread stopped".into()))?
    }
}

fn worker(rx: mpsc::Receiver<Job>) {
    let mut clipboard: Option<arboard::Clipboard> = None;
    #[cfg(target_os = "windows")]
    enigo::set_dpi_awareness().ok();
    for (rgba, auto_paste, at, reply) in rx {
        let result = (|| {
            if clipboard.is_none() {
                clipboard = Some(arboard::Clipboard::new().map_err(|e| Error::Clipboard(e.to_string()))?);
            }
            let cb = clipboard.as_mut().expect("clipboard set above");
            cb.set_image(arboard::ImageData {
                width: rgba.width as usize,
                height: rgba.height as usize,
                bytes: rgba.pixels.into(),
            })
            .map_err(|e| Error::Clipboard(e.to_string()))?;
            if !auto_paste {
                return Ok(DropResult::Copied);
            }
            // Give the OS a moment to publish the new clipboard contents.
            thread::sleep(Duration::from_millis(40));
            if let Some(at) = at
                && let Err(e) = click_at(at)
            {
                tracing::warn!("could not click at the target point: {e}");
            }
            match send_paste_shortcut() {
                Ok(()) => Ok(DropResult::Pasted),
                Err(e) => {
                    tracing::warn!("paste shortcut failed, left on clipboard: {e}");
                    Ok(DropResult::Copied)
                }
            }
        })();
        let _ = reply.send(result);
    }
}

/// Moves the pointer to the point and clicks, so the paste lands in the window and
/// spot the phone pointed at.
fn click_at(at: ClickAt) -> Result<(), String> {
    use enigo::{Button, Coordinate, Direction, Enigo, Mouse, Settings};
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    // macOS input events use logical points; Windows (DPI-aware) and X11 use pixels.
    let (x, y) = if cfg!(target_os = "macos") && at.scale > 0.0 {
        (
            (at.x as f64 / at.scale).round() as i32,
            (at.y as f64 / at.scale).round() as i32,
        )
    } else {
        (at.x, at.y)
    };
    enigo.move_mouse(x, y, Coordinate::Abs).map_err(|e| e.to_string())?;
    thread::sleep(Duration::from_millis(30));
    enigo
        .button(Button::Left, Direction::Click)
        .map_err(|e| e.to_string())?;
    thread::sleep(Duration::from_millis(80));
    Ok(())
}

fn send_paste_shortcut() -> Result<(), String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };
    enigo.key(modifier, Direction::Press).map_err(|e| e.to_string())?;
    let r = enigo
        .key(Key::Unicode('v'), Direction::Click)
        .map_err(|e| e.to_string());
    enigo.key(modifier, Direction::Release).map_err(|e| e.to_string())?;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_png() {
        assert!(matches!(decode_png(b"GIF89a...."), Err(Error::NotPng)));
        assert!(matches!(decode_png(b"\x89PNG\r\n\x1a\ngarbage"), Err(Error::NotPng)));
    }

    #[test]
    fn decodes_png_with_alpha() {
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 0]));
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        let rgba = decode_png(&buf).unwrap();
        assert_eq!((rgba.width, rgba.height), (3, 2));
        assert_eq!(rgba.pixels.len(), 3 * 2 * 4);
        assert_eq!(rgba.pixels[3], 0);
    }
}
