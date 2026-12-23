#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use frameforge_mpv_adapter::MpvPlayer;
use frameforge_tauri_app::commands::{
    ad_detect, audio_sync, cli_args, locale_theme, player, project, scrub, subtitle,
};
use frameforge_tauri_app::setup;
use frameforge_tauri_app::state::{
    CliArgsState, ExportState, LocaleState, ProjectState, ScrubGeneration, ScrubState, ThemeState,
    WaylandState, WindowXidState,
};
use std::sync::{Arc, Mutex};

fn main() {
    // Desktop-entry / shell launch arguments. The .desktop actions use
    // --new-project and --open-file %F; a bare positional path (e.g. from a
    // file manager or `frameforge video.mp4`) opens that file. Consumed
    // once by the frontend via cli_take_pending.
    let mut cli_args_state = CliArgsState::default();
    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--new-project" => cli_args_state.new_project = true,
            "--open-file" => {
                if let Some(p) = argv.next() {
                    cli_args_state.open_path = Some(p);
                }
            }
            s if s.starts_with("--open-file=") => {
                cli_args_state.open_path = Some(s.trim_start_matches("--open-file=").to_string());
            }
            s if !s.starts_with('-') && cli_args_state.open_path.is_none() => {
                cli_args_state.open_path = Some(s.to_string());
            }
            _ => {}
        }
    }

    let player = Arc::new(Mutex::new(
        MpvPlayer::new().expect("failed to create mpv player"),
    ));

    // Export progress / cancellation state shared between project_export and
    // the cancel/progress poll commands.
    let export_state = Arc::new(Mutex::new(ExportState::default()));
    let project_state = Arc::new(Mutex::new(ProjectState::new()));

    tauri::Builder::default()
        .manage(player)
        .manage(Mutex::new(LocaleState::default()))
        .manage(Mutex::new(ThemeState::default()))
        .manage(Arc::new(Mutex::new(ScrubState::default())))
        .manage(ScrubGeneration::default())
        .manage(Mutex::new(WindowXidState::default()))
        .manage(Mutex::new(WaylandState::default()))
        .manage(export_state)
        .manage(project_state)
        .manage(Mutex::new(cli_args_state))
        .invoke_handler(tauri::generate_handler![
            // i18n
            locale_theme::locale_get,
            locale_theme::locale_set,
            // theme
            locale_theme::theme_get,
            locale_theme::theme_set,
            // scrubbing
            scrub::player_scrub_seek,
            scrub::player_scrub_next_frame,
            scrub::player_scrub_prev_frame,
            scrub::scrub_latency,
            // player
            player::player_load,
            player::player_set_fullscreen,
            player::player_play_pause,
            player::player_seek,
            player::player_play_window,
            player::player_clear_window,
            player::player_set_speed,
            player::player_set_volume,
            player::player_set_muted,
            player::player_toggle_fullscreen,
            player::player_state,
            // diagnostics
            player::player_get_last_error,
            player::player_set_hwdec,
            player::player_get_hwdec,
            player::player_set_vo,
            player::player_get_vo,
            player::player_is_wayland,
            // mpv child window resize (X11)
            player::player_resize_child_window,
            // mpv child window visibility (X11) for WebView overlays
            player::player_set_child_window_visible,
            // subtitles
            subtitle::player_get_tracks,
            subtitle::player_select_subtitle_track,
            subtitle::player_disable_subtitles,
            subtitle::player_set_subtitle_visibility,
            subtitle::player_set_subtitle_delay,
            subtitle::player_load_subtitle,
            subtitle::open_subtitle_dialog,
            // project management
            project::project_compatibility,
            project::project_save,
            project::project_load,
            project::project_export,
            project::project_export_with_sync,
            project::project_export_cancel,
            project::project_export_progress,
            project::project_export_encoder,
            project::save_file_dialog,
            project::save_project_dialog,
            project::load_project_dialog,
            project::open_file_dialog,
            project::open_video_files_dialog,
            project::open_folder_dialog,
            project::project_export_delete_ranges,
            project::project_add_delete_ranges,
            project::project_get_delete_ranges,
            project::project_remove_delete_range,
            project::project_clear_delete_ranges,
            project::project_get_info,
            ad_detect::detect_ads,
            ad_detect::fingerprint_add,
            ad_detect::fingerprint_get_all,
            ad_detect::fingerprint_delete,
            ad_detect::fingerprint_confirm,
            ad_detect::ad_detect_export,
            ad_detect::ad_detect_evaluate,
            ad_detect::ad_detect_load_truth,
            project::project_export,
            project::project_export_with_sync,
            project::project_export_cancel,
            project::project_export_progress,
            project::project_export_encoder,
            project::save_file_dialog,
            project::project_export_delete_ranges,
            project::split_video,
            project::media_probe_duration,
            // A/V sync (audio-delay) + per-file persistence
            audio_sync::audio_sync_get,
            audio_sync::audio_sync_set,
            audio_sync::player_set_audio_delay,
            audio_sync::media_detect_av_offset,
            // desktop-entry launch arguments (consumed once at startup)
            cli_args::cli_take_pending,
        ])
        .setup(|app| tauri::async_runtime::block_on(async move { setup::setup(app).await }))
        .run(tauri::generate_context!())
        .expect("error while running tauris application");
}
