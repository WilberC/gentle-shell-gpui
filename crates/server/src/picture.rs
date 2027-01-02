//! The picture behind the host's own theme, for its phone page to draw
//! (`crates/server/web/sky.js`). Only a file beside the theme, recognized by
//! its first bytes as a raster image: an SVG could carry code, and the page
//! has the phone's whole access. Nothing names a path to the phone, and
//! nothing of it crosses the relay.

use std::hash::{Hash as _, Hasher as _};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

/// The largest picture a phone is sent.
const LIMIT: u64 = 8 * 1024 * 1024;
/// The most pixels it may have: a small file can hold a picture that takes
/// more memory than a phone's browser has once decoded (4 bytes each).
const PIXELS: u64 = 24_000_000;

/// A theme's picture and how it is shown: covering the page.
#[derive(Clone)]
pub struct Picture {
    path: PathBuf,
    /// Changes when the file does.
    version: String,
    /// Where it anchors, 0 to 1 each.
    position: [f64; 2],
    /// How much it is calmed toward the theme's background, 0 to 1.
    veil: f64,
}

impl Picture {
    /// As the phone reads it; the picture itself is asked for apart.
    pub fn data(&self) -> Value {
        json!({"version": self.version, "position": self.position, "veil": self.veil})
    }

    /// Its type and bytes, when it still is a picture a phone can be sent.
    pub fn read(&self) -> Option<(&'static str, Vec<u8>)> {
        let mut bytes = Vec::new();
        let file = std::fs::File::open(&self.path).ok()?;
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        Some((kind(&bytes)?, bytes))
    }
}

/// The type of the image `bytes` start, by its signature; `None` for anything
/// else, and for one that doesn't say its size or has more than [`PIXELS`].
fn kind(bytes: &[u8]) -> Option<&'static str> {
    let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return None;
    };
    let size = imagesize::blob_size(bytes).ok()?;
    let pixels = (size.width as u64).checked_mul(size.height as u64)?;
    (1..=PIXELS).contains(&pixels).then_some(kind)
}

/// The picture of a theme file's JSON, in `dir`. One the app covers with a
/// video, or doesn't show covering the window, leaves the colors alone. Any
/// scene or layer the app draws over it isn't drawn on a phone.
pub fn parse(theme: &Value, dir: Option<&Path>) -> Option<Picture> {
    let background = theme.get("background")?;
    if background.get("video").is_some() {
        return None;
    }
    let fit = background.get("fit").and_then(Value::as_str);
    if fit.is_some_and(|fit| !fit.eq_ignore_ascii_case("cover")) {
        return None;
    }
    let name = Path::new(background.get("image")?.as_str()?);
    let mut parts = name.components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return None;
    }
    let path = dir?.join(name);
    let file = std::fs::metadata(&path).ok()?;
    if !file.is_file() || file.len() > LIMIT {
        return None;
    }
    let mut version = std::hash::DefaultHasher::new();
    (&path, file.len(), file.modified().ok()).hash(&mut version);
    let at = |i: usize| {
        let number = background.get("position").and_then(|at| at.get(i));
        number.and_then(Value::as_f64).unwrap_or(0.5).clamp(0., 1.)
    };
    let veil = background.get("veil").or_else(|| theme.get("veil"));
    Some(Picture {
        path,
        version: format!("{:016x}", version.finish()),
        position: [at(0), at(1)],
        veil: veil.and_then(Value::as_f64).unwrap_or(0.5).clamp(0., 1.),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let head = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
        [&head[..], &w.to_be_bytes(), &h.to_be_bytes()].concat()
    }

    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let head = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc2\0\x0b\x08";
        [&head[..], &h.to_be_bytes(), &w.to_be_bytes(), &[0; 8]].concat()
    }

    #[test]
    fn a_picture_too_large_once_decoded_is_refused() {
        assert_eq!(kind(&png(6000, 4000)), Some("image/png"));
        assert_eq!(kind(&jpeg(6000, 4000)), Some("image/jpeg"));
        assert_eq!(kind(&jpeg(6001, 4000)), None);
        for (w, h) in [(6001, 4000), (u32::MAX, u32::MAX), (0, 10)] {
            assert_eq!(kind(&png(w, h)), None, "{w}x{h}");
        }
        assert_eq!(kind(b"\x89PNG\r\n\x1a\n"), None, "no size");
    }

    #[test]
    fn only_a_raster_image_beside_the_theme_is_a_picture() {
        let dir = std::env::temp_dir().join(format!("gentle-picture-{}", std::process::id()));
        let themes = dir.join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        let png = png(64, 32);
        std::fs::write(themes.join("art.png"), &png).unwrap();
        std::fs::write(dir.join("outside.png"), &png).unwrap();
        std::fs::write(themes.join("code.png"), "<svg onload='x()'/>").unwrap();
        let huge = std::fs::File::create(themes.join("huge.png")).unwrap();
        huge.set_len(LIMIT + 1).unwrap();
        let read = |background: Value| parse(&json!({"background": background}), Some(&themes));

        let art = read(json!({"image": "art.png", "position": [-1, 0.25], "veil": 9})).unwrap();
        assert_eq!(art.read(), Some(("image/png", png.clone())));
        let data = art.data();
        assert_eq!(
            (&data["position"], &data["veil"]),
            (&json!([0.0, 0.25]), &json!(1.0))
        );
        assert!(!data.to_string().contains("art"), "no path: {data}");
        let plain = read(json!({"image": "art.png", "scene": "mine.js"})).unwrap();
        assert_eq!(plain.data()["position"], json!([0.5, 0.5]));

        // Another file under the same name is another picture.
        std::fs::write(themes.join("art.png"), jpeg(64, 32)).unwrap();
        let next = read(json!({"image": "art.png"})).unwrap();
        assert_ne!(next.data()["version"], plain.data()["version"]);
        assert_eq!(next.read().unwrap().0, "image/jpeg");

        // What the file holds decides, not its name.
        assert!(read(json!({"image": "code.png"})).unwrap().read().is_none());
        for none in [
            json!({"image": "../outside.png"}),
            json!({"image": dir.join("outside.png")}),
            json!({"image": "gone.png"}),
            json!({"image": "huge.png"}),
            json!({"image": "."}),
            json!({"image": "data:image/png;base64,AAAA"}),
            json!({"image": "art.png", "video": "loop.mp4"}),
            json!({"image": "art.png", "fit": "tile"}),
            json!({"image": 7}),
            json!({}),
        ] {
            assert!(read(none.clone()).is_none(), "{none}");
        }
        assert!(parse(&json!({"background": {"image": "art.png"}}), None).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
