use crate::state::{
    locale_direction, LocaleInfo, LocaleState, ThemeInfo, ThemeState, AVAILABLE_LOCALES,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{command, AppHandle, Manager, State};

/// On-disk UI preferences (locale + theme), persisted across restarts.
/// Previously both lived only in in-memory state with compiled-in
/// defaults, so the user's language/theme choice reset on every launch.
#[derive(Debug, Default, Serialize, Deserialize)]
struct UiPrefs {
    locale: Option<String>,
    theme: Option<String>,
}

fn prefs_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("ui_prefs.json"))
        .map_err(|e| format!("cannot determine app data directory: {e}"))
}

/// Load persisted prefs. Reads are best-effort: an unresolvable data dir,
/// a missing file, or corrupt JSON all yield defaults (the app must still
/// start and apply built-in defaults). Writes, by contrast, must never
/// fail silently — see [`save_prefs`].
fn load_prefs(app: &AppHandle) -> UiPrefs {
    let Ok(path) = prefs_path(app) else {
        return UiPrefs::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Persist `prefs` to `path`, creating parent directories as needed.
/// Every failure (directory creation, serialization, write) is returned
/// with context so callers can surface it instead of reporting success
/// for a preference that will silently vanish on restart.
fn save_prefs_to_path(path: &std::path::Path, prefs: &UiPrefs) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "cannot create UI preferences directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let json = serde_json::to_string(prefs)
        .map_err(|e| format!("cannot serialize UI preferences: {e}"))?;
    std::fs::write(path, json)
        .map_err(|e| format!("cannot write UI preferences to {}: {e}", path.display()))
}

fn save_prefs(app: &AppHandle, prefs: &UiPrefs) -> Result<(), String> {
    save_prefs_to_path(&prefs_path(app)?, prefs)
}

/// Adopt the persisted locale when in-memory state is still at its
/// default. `locale_set` always writes the file, so a persisted value
/// equal to the default needs no adoption.
fn adopt_persisted_locale(app: &AppHandle, state: &mut LocaleState) {
    if state.current == "en" {
        if let Some(loc) = load_prefs(app).locale {
            if AVAILABLE_LOCALES.iter().any(|&l| l == loc) {
                state.current = loc;
            }
        }
    }
}

fn adopt_persisted_theme(app: &AppHandle, state: &mut ThemeState) {
    if state.current == "system" {
        if let Some(theme) = load_prefs(app).theme {
            if matches!(theme.as_str(), "light" | "dark" | "system") {
                state.current = theme;
            }
        }
    }
}

#[command]
pub async fn locale_get(
    app: AppHandle,
    handle: State<'_, Mutex<LocaleState>>,
) -> Result<LocaleInfo, String> {
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    adopt_persisted_locale(&app, &mut s);
    Ok(LocaleInfo {
        current: s.current.clone(),
        available: AVAILABLE_LOCALES.iter().map(|s| s.to_string()).collect(),
        direction: locale_direction(&s.current).to_string(),
    })
}

#[command]
pub async fn locale_set(
    app: AppHandle,
    handle: State<'_, Mutex<LocaleState>>,
    locale: String,
) -> Result<LocaleInfo, String> {
    if !AVAILABLE_LOCALES.iter().any(|&l| l == locale) {
        return Err(format!("unsupported locale: {locale}"));
    }
    // Persist first and propagate failures: reporting success for a locale
    // that was never written would lose the choice on restart. In-memory
    // state is only updated after the save succeeds, so a failed save
    // leaves UI and disk consistent.
    let mut prefs = load_prefs(&app);
    prefs.locale = Some(locale.clone());
    save_prefs(&app, &prefs)?;
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    s.current = locale;
    Ok(LocaleInfo {
        current: s.current.clone(),
        available: AVAILABLE_LOCALES.iter().map(|s| s.to_string()).collect(),
        direction: locale_direction(&s.current).to_string(),
    })
}

#[command]
pub async fn theme_get(
    app: AppHandle,
    handle: State<'_, Mutex<ThemeState>>,
) -> Result<ThemeInfo, String> {
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    adopt_persisted_theme(&app, &mut s);
    let effective = if s.current == "system" {
        // Default to dark on Linux if we can't detect; frontend will override via CSS media query.
        "dark".to_string()
    } else {
        s.current.clone()
    };
    Ok(ThemeInfo {
        current: s.current.clone(),
        effective,
    })
}

#[command]
pub async fn theme_set(
    app: AppHandle,
    handle: State<'_, Mutex<ThemeState>>,
    theme: String,
) -> Result<ThemeInfo, String> {
    if !matches!(theme.as_str(), "light" | "dark" | "system") {
        return Err(format!("unsupported theme: {theme}"));
    }
    // Persist first and propagate failures (see locale_set).
    let mut prefs = load_prefs(&app);
    prefs.theme = Some(theme.clone());
    save_prefs(&app, &prefs)?;
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    s.current = theme.clone();
    let effective = if theme == "system" {
        "dark".to_string()
    } else {
        theme
    };
    Ok(ThemeInfo {
        current: s.current.clone(),
        effective,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_prefs_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ff_prefs_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_prefs_to_path_creates_parent_and_writes() {
        let dir = temp_prefs_dir("ok");
        let path = dir.join("nested").join("ui_prefs.json");
        let prefs = UiPrefs {
            locale: Some("ar".into()),
            theme: Some("dark".into()),
        };
        save_prefs_to_path(&path, &prefs).expect("save must succeed");
        let text = std::fs::read_to_string(&path).expect("prefs file must exist");
        let loaded: UiPrefs = serde_json::from_str(&text).expect("prefs must parse");
        assert_eq!(loaded.locale.as_deref(), Some("ar"));
        assert_eq!(loaded.theme.as_deref(), Some("dark"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_prefs_to_path_parent_is_file_errors() {
        let dir = temp_prefs_dir("blocker");
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let path = blocker.join("ui_prefs.json");
        let err = save_prefs_to_path(&path, &UiPrefs::default())
            .expect_err("parent path is a file: directory creation must fail");
        assert!(
            err.contains("cannot create UI preferences directory"),
            "unexpected error: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_prefs_to_path_target_is_directory_errors() {
        let dir = temp_prefs_dir("isdir");
        let path = dir.join("ui_prefs.json");
        std::fs::create_dir_all(&path).unwrap();
        let err = save_prefs_to_path(&path, &UiPrefs::default())
            .expect_err("target is a directory: write must fail");
        assert!(
            err.contains("cannot write UI preferences"),
            "unexpected error: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
