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

fn prefs_path(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    dir.join("ui_prefs.json")
}

fn load_prefs(app: &AppHandle) -> UiPrefs {
    std::fs::read_to_string(prefs_path(app))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_prefs(app: &AppHandle, prefs: &UiPrefs) {
    let path = prefs_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(prefs) {
        let _ = std::fs::write(path, json);
    }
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
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    s.current = locale.clone();
    drop(s);
    let mut prefs = load_prefs(&app);
    prefs.locale = Some(locale);
    save_prefs(&app, &prefs);
    let s = handle.lock().map_err(|e| e.to_string())?;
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
    let mut s = handle.lock().map_err(|e| e.to_string())?;
    s.current = theme.clone();
    drop(s);
    let mut prefs = load_prefs(&app);
    prefs.theme = Some(theme.clone());
    save_prefs(&app, &prefs);
    let s = handle.lock().map_err(|e| e.to_string())?;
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
