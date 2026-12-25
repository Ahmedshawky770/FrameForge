//! hw-diagnostics: detect VAAPI/NVENC, report active decoder/encoder/interop/copy-back.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostics {
    pub decoder: String,
    pub encoder: String,
    pub interop: String,
    pub copy_back: bool,
    pub hw_rejected_reason: Option<String>,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            decoder: "none".into(),
            encoder: "none".into(),
            interop: "none".into(),
            copy_back: false,
            hw_rejected_reason: Some("HW detection unavailable".into()),
        }
    }
}

pub fn probe_hw() -> Diagnostics {
    let mut reasons: Vec<String> = Vec::new();

    match try_vaapi() {
        Ok(Some(diag)) => return diag,
        Ok(None) => reasons.push("VAAPI: not available or no supported codecs".into()),
        Err(reason) => reasons.push(reason),
    }

    match try_nvenc() {
        Ok(Some(diag)) => return diag,
        Ok(None) => reasons.push("NVENC/NVDEC: not available".into()),
        Err(reason) => reasons.push(reason),
    }

    Diagnostics {
        decoder: "none".into(),
        encoder: "none".into(),
        interop: "none".into(),
        copy_back: false,
        hw_rejected_reason: Some(reasons.join("; ")),
    }
}

///بلغ عن فك التشفير والترميز بشكل مستقل لكل واحد، فلا يُدّعى دعم الترميز
///على عتاد يدعم فك التشفيرのみ (مثال: AMD Oland/SI حيث التشفير غير مدعوم).
fn try_vaapi() -> Result<Option<Diagnostics>, String> {
    let _ = ffmpeg_next::init();
    let decode = ffmpeg_next::codec::decoder::find_by_name("h264_vaapi").is_some();
    let encode = ffmpeg_next::codec::encoder::find_by_name("h264_vaapi").is_some();
    if !decode && !encode {
        return Ok(None);
    }
    let render_nodes = find_render_nodes();
    let interop = if render_nodes.iter().any(|p| p.exists()) {
        "drm"
    } else {
        "x11"
    };
    Ok(Some(Diagnostics {
        decoder: if decode {
            "vaapi:h264".into()
        } else {
            "none".into()
        },
        encoder: if encode {
            "vaapi:h264".into()
        } else {
            "none".into()
        },
        interop: interop.into(),
        copy_back: true,
        hw_rejected_reason: None,
    }))
}

///مثل VAAPI: بلِّغ عن فك التشفير والترميز بشكل مستقل لكل واحد.
fn try_nvenc() -> Result<Option<Diagnostics>, String> {
    let _ = ffmpeg_next::init();
    let decode = ffmpeg_next::codec::decoder::find_by_name("h264_nvdec").is_some();
    let encode = ffmpeg_next::codec::encoder::find_by_name("h264_nvenc").is_some();
    if !decode && !encode {
        return Ok(None);
    }
    Ok(Some(Diagnostics {
        decoder: if decode {
            "nvdec".into()
        } else {
            "none".into()
        },
        encoder: if encode {
            "nvenc".into()
        } else {
            "none".into()
        },
        interop: "cuda".into(),
        copy_back: true,
        hw_rejected_reason: None,
    }))
}

fn find_render_nodes() -> Vec<PathBuf> {
    let mut nodes = Vec::new();
    let dri_path = Path::new("/dev/dri");
    if let Ok(entries) = std::fs::read_dir(dri_path) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("renderD") {
                nodes.push(entry.path());
            }
        }
    }
    nodes.sort();
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_default_none() {
        let d = Diagnostics::default();
        assert_eq!(d.decoder, "none");
        assert!(d.hw_rejected_reason.is_some());
    }

    #[test]
    fn find_render_nodes_returns_sorted() {
        let nodes = find_render_nodes();
        let mut sorted = nodes.clone();
        sorted.sort();
        assert_eq!(nodes, sorted);
    }
}
