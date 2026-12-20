//! EDL (Edit Decision List) export for ad detection results.
//!
//! Supports multiple export formats:
//!   - EDL (Edit Decision List) - professional video editing format
//!   - Chapters - for video players (MPV, VLC, etc.)
//!   - ranges.json - FrameForge delete-ranges format
//!   - CSV - spreadsheet-compatible format
//!   - JSON - full candidate data with confidence and signals

use crate::AdCandidate;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::path::Path;

/// An EDL entry marking a range to delete (an ad break).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdlEntry {
    pub start_sec: f64,
    pub end_sec: f64,
    pub event_type: EdlEventType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EdlEventType {
    /// Commercial break to be removed
    Commercial,
    /// Chapter marker (keep but mark)
    Chapter,
}

/// Export format options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    /// FrameForge delete-ranges JSON
    RangesJson,
    /// EDL (Edit Decision List) text
    Edl,
    /// Chapter markers for video players
    Chapters,
    /// CSV spreadsheet
    Csv,
    /// Full JSON with metadata
    Json,
}

/// Convert AdCandidate list to EDL entries.
pub fn candidates_to_edl(candidates: &[AdCandidate]) -> Vec<EdlEntry> {
    candidates
        .iter()
        .map(|c| EdlEntry {
            start_sec: c.start_sec,
            end_sec: c.end_sec,
            event_type: EdlEventType::Commercial,
        })
        .collect()
}

/// Convert EDL entries to delete-range pairs (start, end) in seconds.
pub fn edl_to_delete_ranges(edl: &[EdlEntry]) -> Vec<(f64, f64)> {
    edl.iter().map(|e| (e.start_sec, e.end_sec)).collect()
}

/// Convert seconds to HH:MM:SS.mmm format.
fn format_timecode(secs: f64) -> String {
    let total_ms = (secs * 1000.0).round() as i64;
    let h = total_ms / 3_600_000;
    let m = (total_ms % 3_600_000) / 60_000;
    let s = (total_ms % 60_000) / 1000;
    let ms = total_ms % 1000;
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

/// Convert seconds to HH:MM:SS format (for chapters).
fn format_chapter_time(secs: f64) -> String {
    let total_ms = (secs * 1000.0).round() as i64;
    let h = total_ms / 3_600_000;
    let m = (total_ms % 3_600_000) / 60_000;
    let s = (total_ms % 60_000) / 1000;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Export candidates to FrameForge ranges.json format.
pub fn export_ranges_json(candidates: &[AdCandidate]) -> String {
    let ranges: Vec<serde_json::Value> = candidates
        .iter()
        .map(|c| {
            serde_json::json!({
                "start": c.start_sec,
                "end": c.end_sec,
                "confidence": c.confidence,
                "signals": c.signals,
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "ad_ranges": ranges,
        "count": ranges.len(),
    }))
    .unwrap_or_default()
}

/// Export candidates to EDL format (CMX3600 compatible).
pub fn export_edl(candidates: &[AdCandidate]) -> String {
    let mut out = String::new();
    writeln!(out, "TITLE: FrameForge Ad Detection").unwrap();
    writeln!(out, "FCM: NON-DROP FRAME").unwrap();
    writeln!(out).unwrap();

    for (i, c) in candidates.iter().enumerate() {
        let event_num = i + 1;
        let start_tc = format_timecode(c.start_sec);
        let end_tc = format_timecode(c.end_sec);
        // EDL format: Event number, track, transition, duration, source start, source end, record start, record end
        writeln!(
            out,
            "{event_num:03}  AX       V     C        {start_tc} {end_tc} {start_tc} {end_tc}"
        )
        .unwrap();
        writeln!(
            out,
            "      * FROM CLIP NAME: Ad_{event_num:03}  Confidence: {:.0}%",
            c.confidence * 100.0
        )
        .unwrap();
        writeln!(out).unwrap();
    }
    out
}

/// Export candidates as chapter markers for video players.
pub fn export_chapters(candidates: &[AdCandidate]) -> String {
    let mut out = String::new();
    writeln!(out, "# FrameForge Ad Detection Chapters").unwrap();
    writeln!(out, "# Format: HH:MM:SS Chapter Name").unwrap();
    writeln!(out).unwrap();

    for (i, c) in candidates.iter().enumerate() {
        let time = format_chapter_time(c.start_sec);
        writeln!(
            out,
            "{time} Ad Break {i} (confidence {:.0}%)",
            c.confidence * 100.0
        )
        .unwrap();
    }
    out
}

/// Export candidates to CSV format.
pub fn export_csv(candidates: &[AdCandidate]) -> String {
    let mut out = String::new();
    writeln!(out, "start_sec,end_sec,duration_sec,confidence,signals").unwrap();
    for c in candidates {
        let signals = c
            .signals
            .iter()
            .map(|s| format!("{:?}", s))
            .collect::<Vec<_>>()
            .join(";");
        writeln!(
            out,
            "{:.3},{:.3},{:.3},{:.3},{}",
            c.start_sec,
            c.end_sec,
            c.end_sec - c.start_sec,
            c.confidence,
            signals
        )
        .unwrap();
    }
    out
}

/// Export candidates in the specified format.
pub fn export_candidates(candidates: &[AdCandidate], format: ExportFormat) -> String {
    match format {
        ExportFormat::RangesJson => export_ranges_json(candidates),
        ExportFormat::Edl => export_edl(candidates),
        ExportFormat::Chapters => export_chapters(candidates),
        ExportFormat::Csv => export_csv(candidates),
        ExportFormat::Json => serde_json::to_string_pretty(candidates).unwrap_or_default(),
    }
}

/// Save exported content to a file.
pub fn save_export(path: &Path, content: &str) -> Result<(), std::io::Error> {
    std::fs::write(path, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_timecode() {
        let tc = format_timecode(3661.5);
        assert_eq!(tc, "01:01:01.500");
    }

    #[test]
    fn test_export_ranges_json() {
        let candidates = vec![AdCandidate {
            start_sec: 10.0,
            end_sec: 20.0,
            confidence: 0.9,
            signals: vec![],
        }];
        let json = export_ranges_json(&candidates);
        assert!(json.contains("10.0"));
        assert!(json.contains("20.0"));
        assert!(json.contains("confidence"));
    }

    #[test]
    fn test_export_edl() {
        let candidates = vec![AdCandidate {
            start_sec: 10.0,
            end_sec: 20.0,
            confidence: 0.9,
            signals: vec![],
        }];
        let edl = export_edl(&candidates);
        assert!(edl.contains("00:00:10.000"));
        assert!(edl.contains("00:00:20.000"));
    }

    #[test]
    fn test_export_chapters() {
        let candidates = vec![AdCandidate {
            start_sec: 10.0,
            end_sec: 20.0,
            confidence: 0.9,
            signals: vec![],
        }];
        let chapters = export_chapters(&candidates);
        assert!(chapters.contains("00:00:10"));
    }

    #[test]
    fn test_export_csv() {
        let candidates = vec![AdCandidate {
            start_sec: 10.0,
            end_sec: 20.0,
            confidence: 0.9,
            signals: vec![],
        }];
        let csv = export_csv(&candidates);
        assert!(csv.contains("10.000"));
        assert!(csv.contains("20.000"));
        assert!(csv.contains("10.000"));
    }
}
