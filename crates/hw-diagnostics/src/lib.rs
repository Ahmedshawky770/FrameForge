//! hw-diagnostics: detect VAAPI/NVENC, report active decoder/encoder/interop/copy-back.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Hard cap for each external probe subprocess (`vainfo`, `nvidia-smi`).
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Run a probe subprocess with a hard timeout (M14): poll `try_wait`
/// every 50ms and kill the child on expiry instead of waiting forever
/// (a hung driver tool must not hang startup/diagnostics).
/// `Err(reason)` covers spawn failure and timeout; callers record the
/// reason in `Diagnostics::hw_rejected_reason`.
fn run_with_timeout(program: &str, args: &[&str]) -> Result<Output, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: failed to start: {e}"))?;
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                return child
                    .wait_with_output()
                    .map_err(|e| format!("{program}: failed to collect output: {e}"));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{program}: timed out after {}s (killed)",
                        PROBE_TIMEOUT.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("{program}: failed while waiting: {e}"));
            }
        }
    }
}

fn try_vaapi() -> Result<Option<Diagnostics>, String> {
    try_vaapi_vainfo()
}

fn try_nvenc() -> Result<Option<Diagnostics>, String> {
    try_nvenc_nvidia_smi()
}

fn try_vaapi_vainfo() -> Result<Option<Diagnostics>, String> {
    let output = run_with_timeout("vainfo", &[])?;
    if !output.status.success() {
        return Ok(None);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);

    let mut decode_codecs = Vec::new();
    let mut encode_codecs = Vec::new();

    for line in stdout.lines() {
        let line = line.trim();
        if line.contains("VAProfileH264") && line.contains("VAEntrypointVLD") {
            decode_codecs.push("h264");
        }
        if line.contains("VAProfileHEVC") && line.contains("VAEntrypointVLD") {
            decode_codecs.push("hevc");
        }
        if line.contains("VAProfileVP9") && line.contains("VAEntrypointVLD") {
            decode_codecs.push("vp9");
        }
        if line.contains("VAProfileAV1") && line.contains("VAEntrypointVLD") {
            decode_codecs.push("av1");
        }
        if line.contains("VAProfileH264") && line.contains("VAEntrypointEncSlice") {
            encode_codecs.push("h264");
        }
        if line.contains("VAProfileHEVC") && line.contains("VAEntrypointEncSlice") {
            encode_codecs.push("hevc");
        }
        if line.contains("VAProfileVP9") && line.contains("VAEntrypointEncSlice") {
            encode_codecs.push("vp9");
        }
        if line.contains("VAProfileAV1") && line.contains("VAEntrypointEncSlice") {
            encode_codecs.push("av1");
        }
    }

    if decode_codecs.is_empty() && encode_codecs.is_empty() {
        return Ok(None);
    }

    let render_nodes = find_render_nodes();
    let interop = if render_nodes.iter().any(|p| p.exists()) {
        "drm"
    } else {
        "x11"
    };

    let decoder = if decode_codecs.is_empty() {
        "none".into()
    } else {
        format!("vaapi:{}", decode_codecs.join(","))
    };
    let encoder = if encode_codecs.is_empty() {
        "none".into()
    } else {
        format!("vaapi:{}", encode_codecs.join(","))
    };

    Ok(Some(Diagnostics {
        decoder,
        encoder,
        interop: interop.into(),
        copy_back: true,
        hw_rejected_reason: None,
    }))
}

fn try_nvenc_nvidia_smi() -> Result<Option<Diagnostics>, String> {
    let output = run_with_timeout("nvidia-smi", &["--query-gpu=name", "--format=csv,noheader"])?;
    if !output.status.success() {
        return Ok(None);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    if stdout.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(Diagnostics {
        decoder: "nvdec".into(),
        encoder: "nvenc".into(),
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
    fn run_with_timeout_missing_program_errs() {
        let err = run_with_timeout("frameforge-no-such-probe-program", &[])
            .expect_err("missing program must error, not hang");
        assert!(err.contains("frameforge-no-such-probe-program"), "{err}");
    }

    #[test]
    fn find_render_nodes_returns_sorted() {
        let nodes = find_render_nodes();
        let mut sorted = nodes.clone();
        sorted.sort();
        assert_eq!(nodes, sorted);
    }
}
