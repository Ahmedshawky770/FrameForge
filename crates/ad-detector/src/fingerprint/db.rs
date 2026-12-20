//! Ad fingerprint database (SQLite).
//!
//! Stores confirmed ad fingerprints (video bHash + audio chroma) so that
//! repeated ads on the same channel can be matched automatically without
//! human review. This is the key to approaching 100% accuracy for known ads.

use rusqlite::{Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A confirmed ad fingerprint stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdFingerprint {
    pub id: Option<i64>,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub video_hash: String,
    pub audio_hash: String,
    pub channel_id: Option<String>,
    pub program_id: Option<String>,
    pub confidence: f32,
    pub confirmed_by_user: bool,
    pub created_at: Option<String>,
}

/// A match result from the fingerprint database.
#[derive(Debug, Clone)]
pub struct FingerprintMatch {
    pub fingerprint_id: i64,
    pub similarity: f32, // 0.0 ..= 1.0
    pub matched_start: f64,
    pub matched_end: f64,
}

/// Open (or create) the fingerprint database at the given path.
pub fn open_db(path: &Path) -> SqlResult<Connection> {
    let conn = Connection::open(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Initialize the database schema.
fn init_schema(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS ad_fingerprints (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            start_sec REAL NOT NULL,
            end_sec REAL NOT NULL,
            duration_sec REAL NOT NULL,
            video_hash TEXT NOT NULL,
            audio_hash TEXT NOT NULL,
            channel_id TEXT,
            program_id TEXT,
            confidence REAL NOT NULL DEFAULT 1.0,
            confirmed_by_user INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_ad_fingerprints_video_hash
            ON ad_fingerprints(video_hash);
        CREATE INDEX IF NOT EXISTS idx_ad_fingerprints_channel_program
            ON ad_fingerprints(channel_id, program_id);
        "#,
    )?;
    Ok(())
}

/// Insert a new confirmed ad fingerprint.
pub fn insert_fingerprint(conn: &Connection, fp: &AdFingerprint) -> SqlResult<i64> {
    conn.execute(
        r#"
        INSERT INTO ad_fingerprints
            (start_sec, end_sec, duration_sec, video_hash, audio_hash,
             channel_id, program_id, confidence, confirmed_by_user, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, datetime('now'))
        "#,
        rusqlite::params![
            fp.start_sec,
            fp.end_sec,
            fp.duration_sec,
            fp.video_hash,
            fp.audio_hash,
            fp.channel_id,
            fp.program_id,
            fp.confidence,
            fp.confirmed_by_user as i32,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Find fingerprints similar to the given video/audio hashes.
/// Returns matches ordered by similarity descending.
pub fn find_matches(
    conn: &Connection,
    video_hash: &str,
    audio_hash: &str,
    min_similarity: f32,
    limit: usize,
) -> SqlResult<Vec<FingerprintMatch>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, start_sec, end_sec, video_hash, audio_hash
        FROM ad_fingerprints
        ORDER BY start_sec
        "#,
    )?;

    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, f64>(1)?,
            row.get::<_, f64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;

    let mut matches: Vec<FingerprintMatch> = Vec::new();
    for row in rows {
        let (id, start_sec, end_sec, stored_video_hash, stored_audio_hash) = row?;
        let video_sim = crate::fingerprint::hamming_similarity(video_hash, &stored_video_hash);
        let audio_sim = crate::fingerprint::hamming_similarity(audio_hash, &stored_audio_hash);
        let similarity = (video_sim * 0.6 + audio_sim * 0.4).clamp(0.0, 1.0);

        if similarity >= min_similarity {
            matches.push(FingerprintMatch {
                fingerprint_id: id,
                similarity,
                matched_start: start_sec,
                matched_end: end_sec,
            });
        }
    }

    matches.sort_by(|a, b| b.similarity.partial_cmp(&a.similarity).unwrap());
    matches.truncate(limit);
    Ok(matches)
}

/// Get all fingerprints for a channel/program.
pub fn get_fingerprints(
    conn: &Connection,
    channel_id: Option<&str>,
    program_id: Option<&str>,
) -> SqlResult<Vec<AdFingerprint>> {
    let mut query = String::from(
        "SELECT id, start_sec, end_sec, duration_sec, video_hash, audio_hash, \
         channel_id, program_id, confidence, confirmed_by_user, created_at \
         FROM ad_fingerprints WHERE 1=1",
    );
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

    if let Some(cid) = channel_id {
        query.push_str(" AND channel_id = ?");
        params.push(Box::new(cid.to_string()));
    }
    if let Some(pid) = program_id {
        query.push_str(" AND program_id = ?");
        params.push(Box::new(pid.to_string()));
    }

    query.push_str(" ORDER BY start_sec");

    let mut stmt = conn.prepare(&query)?;
    let param_refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let rows = stmt.query_map(&param_refs[..], |row| {
        Ok(AdFingerprint {
            id: row.get(0)?,
            start_sec: row.get(1)?,
            end_sec: row.get(2)?,
            duration_sec: row.get(3)?,
            video_hash: row.get(4)?,
            audio_hash: row.get(5)?,
            channel_id: row.get(6)?,
            program_id: row.get(7)?,
            confidence: row.get(8)?,
            confirmed_by_user: row.get::<_, i32>(9)? != 0,
            created_at: row.get(9)?,
        })
    })?;

    let mut fps = Vec::new();
    for row in rows {
        fps.push(row?);
    }
    Ok(fps)
}

/// Mark a fingerprint as user-confirmed.
pub fn confirm_fingerprint(conn: &Connection, id: i64) -> SqlResult<()> {
    conn.execute(
        "UPDATE ad_fingerprints SET confirmed_by_user = 1 WHERE id = ?1",
        rusqlite::params![id],
    )?;
    Ok(())
}

/// Delete a fingerprint by ID.
pub fn delete_fingerprint(conn: &Connection, id: i64) -> SqlResult<()> {
    conn.execute(
        "DELETE FROM ad_fingerprints WHERE id = ?1",
        rusqlite::params![id],
    )?;
    Ok(())
}

/// Compute Hamming distance between two hex hash strings.
/// Both strings must have the same length (even number of hex chars).
pub fn hamming_distance_hex(a: &str, b: &str) -> u32 {
    let bytes_a = hex_decode(a);
    let bytes_b = hex_decode(b);
    let n = bytes_a.len().min(bytes_b.len());
    let mut dist: u32 = 0;
    for i in 0..n {
        dist += (bytes_a[i] ^ bytes_b[i]).count_ones();
    }
    dist
}

fn hex_decode(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hamming_distance_hex() {
        let a = "ff";
        let b = "00";
        assert_eq!(hamming_distance_hex(a, b), 8);

        let a = "ff";
        let b = "ff";
        assert_eq!(hamming_distance_hex(a, b), 0);

        let a = "f0";
        let b = "0f";
        assert_eq!(hamming_distance_hex(a, b), 8);
    }

    #[test]
    fn test_insert_and_find_match() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        let fp = AdFingerprint {
            id: None,
            start_sec: 10.0,
            end_sec: 20.0,
            duration_sec: 10.0,
            video_hash: "ff".to_string(),
            audio_hash: "ff".to_string(),
            channel_id: Some("ch1".to_string()),
            program_id: Some("prog1".to_string()),
            confidence: 1.0,
            confirmed_by_user: true,
            created_at: None,
        };
        let id = insert_fingerprint(&conn, &fp).unwrap();
        assert_eq!(id, 1);

        let matches = find_matches(&conn, "ff", "ff", 0.5, 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert!((matches[0].similarity - 1.0).abs() < 1e-6);
    }
}
