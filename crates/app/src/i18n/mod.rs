pub mod en;
pub mod es;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    En,
    Es,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::En, Language::Es];

    pub fn label(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Es => "Español",
        }
    }
}

pub struct Strings {
    // General
    pub untitled_project: &'static str,
    pub close: &'static str,
    pub cancel: &'static str,
    pub save: &'static str,
    pub discard: &'static str,
    pub discard_and_cancel_export: &'static str,
    pub restore: &'static str,
    pub reset: &'static str,
    pub browse: &'static str,
    pub clear_filters: &'static str,

    // Top bar & menus
    pub menu_file: &'static str,
    pub menu_edit: &'static str,
    pub menu_help: &'static str,
    pub menu_shortcuts: &'static str,
    pub menu_about: &'static str,
    pub menu_new_project: &'static str,
    pub menu_import_media: &'static str,
    pub menu_open_project: &'static str,
    pub menu_open_recent: &'static str,
    pub menu_no_recent_projects: &'static str,
    pub menu_clear_recent: &'static str,
    pub menu_import_srt: &'static str,
    pub menu_export_srt: &'static str,
    pub menu_save_project: &'static str,
    pub menu_save_as: &'static str,
    pub menu_undo: &'static str,
    pub menu_redo: &'static str,
    pub menu_copy: &'static str,
    pub menu_paste_playhead: &'static str,
    pub menu_duplicate: &'static str,
    pub menu_split_playhead: &'static str,
    pub menu_delete_clip: &'static str,
    pub menu_preferences: &'static str,
    pub export_btn: &'static str,
    pub export_btn_tip: &'static str,
    pub canvas_preset_auto: &'static str,
    pub canvas_preset_16_9: &'static str,
    pub canvas_preset_9_16: &'static str,
    pub canvas_preset_1_1: &'static str,
    pub canvas_preset_tip: &'static str,
    pub ffmpeg_missing_banner: &'static str,
    pub ffmpeg_recheck_btn: &'static str,

    // Unsaved & autosave modals
    pub confirm_new_title: &'static str,
    pub confirm_open_title: &'static str,
    pub confirm_exit_title: &'static str,
    pub confirm_msg_export_and_dirty: &'static str,
    pub confirm_msg_export_only: &'static str,
    pub confirm_msg_dirty_only: &'static str,
    pub autosave_title: &'static str,
    pub autosave_msg: &'static str,

    // Preferences modal
    pub prefs_title: &'static str,
    pub prefs_language: &'static str,
    pub prefs_preview_quality: &'static str,
    pub prefs_autosave_interval: &'static str,
    pub prefs_autosave_disabled: &'static str,
    pub prefs_use_proxies: &'static str,
    pub prefs_auto_proxy_over_1080p: &'static str,
    pub prefs_clear_proxy_cache: &'static str,
    pub prefs_portable_hint: &'static str,
    pub prefs_whisper_section: &'static str,
    pub prefs_whisper_cli: &'static str,
    pub prefs_whisper_cli_placeholder: &'static str,
    pub prefs_whisper_model: &'static str,
    pub prefs_whisper_model_placeholder: &'static str,
    pub prefs_whisper_language: &'static str,
    pub prefs_whisper_lang_auto: &'static str,
    pub prefs_whisper_autodetected: &'static str,

    // Left panel tabs & drop overlay
    pub tab_media: &'static str,
    pub tab_titles: &'static str,
    pub tab_inspector: &'static str,
    pub drop_one_file: &'static str,
    pub drop_hint: &'static str,
    pub filter_multimedia: &'static str,
    pub filter_subtitles: &'static str,

    // Media tab
    pub import_files_btn: &'static str,
    pub import_files_tip: &'static str,
    pub filter_btn: &'static str,
    pub filter_btn_tip: &'static str,
    pub filter_search_hint: &'static str,
    pub filter_type_label: &'static str,
    pub filter_type_all: &'static str,
    pub filter_type_video: &'static str,
    pub filter_type_audio: &'static str,
    pub filter_type_image: &'static str,
    pub filter_sort_label: &'static str,
    pub filter_sort_none: &'static str,
    pub filter_sort_newest: &'static str,
    pub filter_sort_oldest: &'static str,
    pub media_drop_title: &'static str,
    pub media_drop_sub: &'static str,
    pub media_no_match: &'static str,
    pub media_missing_badge: &'static str,
    pub media_generate_proxy: &'static str,
    pub media_proxy_badge: &'static str,
    pub media_proxy_generating_badge: &'static str,
    pub media_relocate_btn: &'static str,
    pub media_delete_one: &'static str,
    pub media_in_timeline_tip: &'static str,
    pub media_default_tip: &'static str,
    pub media_loading_sub: &'static str,
    pub media_empty_zone_tip: &'static str,

    // Titles tab
    pub titles_header: &'static str,
    pub titles_desc: &'static str,
    pub titles_center_name: &'static str,
    pub titles_center_btn: &'static str,
    pub titles_center_default: &'static str,
    pub titles_lower_name: &'static str,
    pub titles_lower_btn: &'static str,
    pub titles_lower_default: &'static str,
    pub titles_badge_name: &'static str,
    pub titles_badge_btn: &'static str,
    pub titles_badge_default: &'static str,
    pub titles_whisper_section: &'static str,
    pub titles_whisper_btn: &'static str,
    pub titles_whisper_btn_tip: &'static str,
    pub whisper_status_running: &'static str,
    pub whisper_top_pill: &'static str,
    pub whisper_status_empty: &'static str,
    pub whisper_err_no_audio: &'static str,
    pub whisper_err_missing_config: &'static str,

    // Inspector tab
    pub insp_no_clip_title: &'static str,
    pub insp_no_clip_sub: &'static str,
    pub insp_kind_text: &'static str,
    pub insp_kind_audio: &'static str,
    pub insp_kind_video: &'static str,
    pub insp_start: &'static str,
    pub insp_duration: &'static str,
    pub insp_content_style: &'static str,
    pub insp_text_hint: &'static str,
    pub insp_size: &'static str,
    pub insp_color: &'static str,
    pub insp_bg_checkbox: &'static str,
    pub insp_bg_color: &'static str,
    pub insp_font: &'static str,
    pub insp_font_default: &'static str,
    pub insp_outline: &'static str,
    pub insp_outline_color: &'static str,
    pub insp_shadow: &'static str,
    pub insp_shadow_color: &'static str,
    pub insp_shadow_x: &'static str,
    pub insp_shadow_y: &'static str,
    pub insp_opacity: &'static str,
    pub insp_position_card: &'static str,
    pub insp_horizontal: &'static str,
    pub insp_vertical: &'static str,
    pub insp_align_left: &'static str,
    pub insp_align_center: &'static str,
    pub insp_align_right: &'static str,
    pub insp_align_top: &'static str,
    pub insp_align_middle: &'static str,
    pub insp_align_bottom: &'static str,
    pub insp_pos_x: &'static str,
    pub insp_pos_y: &'static str,
    pub insp_text_tip: &'static str,
    pub insp_video_audio_card: &'static str,
    pub insp_volume: &'static str,
    pub insp_speed: &'static str,
    pub insp_audio_detached_note: &'static str,
    pub insp_transform_card: &'static str,
    pub insp_scale: &'static str,
    pub insp_rotation: &'static str,
    pub insp_crop_left: &'static str,
    pub insp_crop_right: &'static str,
    pub insp_crop_top: &'static str,
    pub insp_crop_bottom: &'static str,
    pub insp_flip_h: &'static str,
    pub insp_flip_v: &'static str,
    pub insp_fit: &'static str,
    pub insp_fit_tip: &'static str,
    pub insp_fill: &'static str,
    pub insp_fill_tip: &'static str,
    pub insp_audio_denoise: &'static str,
    pub insp_audio_denoise_tip: &'static str,
    pub insp_audio_normalize: &'static str,
    pub insp_audio_normalize_tip: &'static str,
    pub insp_color_card: &'static str,
    pub insp_brightness: &'static str,
    pub insp_contrast: &'static str,
    pub insp_saturation: &'static str,
    pub insp_effect_card: &'static str,
    pub insp_blur_none: &'static str,
    pub insp_blur_blur: &'static str,
    pub insp_blur_pixelate: &'static str,
    pub insp_blur_strength: &'static str,
    pub insp_text_anim_card: &'static str,
    pub insp_text_anim_none: &'static str,
    pub insp_text_anim_fade: &'static str,
    pub insp_text_anim_slide_up: &'static str,
    pub insp_text_anim_slide_down: &'static str,
    pub insp_text_anim_pop: &'static str,
    pub insp_text_anim_duration: &'static str,
    pub insp_fade_card: &'static str,
    pub insp_fade_in: &'static str,
    pub insp_fade_out: &'static str,
    pub insp_transition_card: &'static str,
    pub insp_transition_none: &'static str,
    pub insp_transition_crossfade: &'static str,
    pub insp_transition_dip_to_black: &'static str,
    pub insp_transition_duration: &'static str,
    pub insp_transition_tip: &'static str,
    pub insp_swatch_white: &'static str,
    pub insp_swatch_yellow: &'static str,
    pub insp_swatch_purple: &'static str,
    pub insp_swatch_cyan: &'static str,
    pub insp_swatch_black: &'static str,
    pub insp_keyframes: &'static str,
    pub insp_kf_toggle_tip: &'static str,
    pub insp_kf_prev_tip: &'static str,
    pub insp_kf_next_tip: &'static str,
    pub insp_kf_easing: &'static str,
    pub insp_kf_easing_linear: &'static str,
    pub insp_kf_easing_ease_in: &'static str,
    pub insp_kf_easing_ease_out: &'static str,
    pub insp_kf_easing_ease_in_out: &'static str,

    // Preview panel
    pub preview_empty_sub: &'static str,
    pub preview_empty_title: &'static str,
    pub preview_step_back_tip: &'static str,
    pub preview_step_forward_tip: &'static str,
    pub preview_res_orig: &'static str,
    pub preview_res_480: &'static str,
    pub preview_res_640: &'static str,
    pub preview_res_960: &'static str,
    pub preview_res_opt_480: &'static str,
    pub preview_res_opt_640: &'static str,
    pub preview_res_opt_960: &'static str,
    pub preview_res_opt_orig: &'static str,
    pub preview_unmute_tip: &'static str,
    pub preview_mute_tip: &'static str,
    pub preview_skip_back: &'static str,
    pub preview_skip_forward: &'static str,
    pub preview_play: &'static str,
    pub preview_pause: &'static str,
    pub preview_play_tip: &'static str,
    pub preview_stop: &'static str,
    pub preview_stop_tip: &'static str,
    pub preview_vu_tip: &'static str,
    pub preview_snapshot_tip: &'static str,
    pub filter_images: &'static str,

    // Timeline
    pub tl_split_btn: &'static str,
    pub tl_split_tip: &'static str,
    pub tl_split_pill_tip: &'static str,
    pub tl_delete_btn: &'static str,
    pub tl_delete_tip: &'static str,
    pub tl_text_btn: &'static str,
    pub tl_text_tip: &'static str,
    pub tl_snap_on: &'static str,
    pub tl_snap_off: &'static str,
    pub tl_snap_tip: &'static str,
    pub tl_ripple_on: &'static str,
    pub tl_ripple_off: &'static str,
    pub tl_ripple_tip: &'static str,
    pub tl_auto_crossfade_on: &'static str,
    pub tl_auto_crossfade_off: &'static str,
    pub tl_auto_crossfade_tip: &'static str,
    pub tl_undo_tip: &'static str,
    pub tl_redo_tip: &'static str,
    pub tl_clear_range_btn: &'static str,
    pub tl_clear_range_tip: &'static str,
    pub tl_zoom: &'static str,
    pub tl_add_marker_tip: &'static str,
    pub tl_zoom_fit_tip: &'static str,
    pub tl_marker_jump: &'static str,
    pub tl_marker_delete: &'static str,
    pub tl_marker_tip: &'static str,
    pub tl_tracks_corner: &'static str,
    pub tl_collapse_tip: &'static str,
    pub tl_expand_tip: &'static str,
    pub tl_lock_tip: &'static str,
    pub tl_unlock_tip: &'static str,
    pub tl_mute_tip: &'static str,
    pub tl_unmute_tip: &'static str,
    pub tl_solo_tip: &'static str,
    pub tl_unsolo_tip: &'static str,
    pub tl_hide_tip: &'static str,
    pub tl_show_tip: &'static str,
    pub tl_add_text_tip: &'static str,
    pub tl_track_locked_tip: &'static str,
    pub tl_add_video_above: &'static str,
    pub tl_add_text_above: &'static str,
    pub tl_add_audio_above: &'static str,
    pub tl_add_video_below: &'static str,
    pub tl_add_text_below: &'static str,
    pub tl_add_audio_below: &'static str,
    pub tl_delete_track: &'static str,
    pub tl_missing_prefix: &'static str,
    pub tl_ctx_relocate: &'static str,
    pub tl_ctx_reattach: &'static str,
    pub tl_ctx_reattach_disabled: &'static str,
    pub tl_ctx_reattach_tip: &'static str,
    pub tl_ctx_detach: &'static str,
    pub tl_ctx_already_detached: &'static str,
    pub tl_ctx_open_inspector: &'static str,
    pub tl_ctx_export_clip: &'static str,
    pub tl_ctx_split: &'static str,
    pub tl_ctx_copy: &'static str,
    pub tl_ctx_paste: &'static str,
    pub tl_ctx_duplicate: &'static str,
    pub tl_ctx_delete: &'static str,
    pub tl_ctx_ripple_delete: &'static str,
    pub tl_ctx_copy_attrs: &'static str,
    pub tl_ctx_paste_attrs: &'static str,
    pub tl_ctx_close_gap: &'static str,
    pub tl_ctx_add_crossfade: &'static str,
    pub tl_ctx_remove_transition: &'static str,
    pub tl_ctx_freeze_frame: &'static str,
    pub tl_ctx_generate_subtitles: &'static str,
    pub tl_ctx_delete_keyframe: &'static str,

    // Export modal & errors
    pub export_title: &'static str,
    pub export_title_hevc: &'static str,
    pub export_title_mp3: &'static str,
    pub export_title_wav: &'static str,
    pub export_untitled_file: &'static str,
    pub export_untitled_file_mp3: &'static str,
    pub export_untitled_file_wav: &'static str,
    pub export_output_card: &'static str,
    pub export_video_title_label: &'static str,
    pub export_video_title_hint: &'static str,
    pub export_folder_label: &'static str,
    pub export_folder_hint: &'static str,
    pub export_quality_card: &'static str,
    pub export_format: &'static str,
    pub export_fmt_mp4_h264: &'static str,
    pub export_fmt_mp4_hevc: &'static str,
    pub export_fmt_mp3: &'static str,
    pub export_fmt_wav: &'static str,
    pub export_quality: &'static str,
    pub export_quality_high: &'static str,
    pub export_quality_balanced: &'static str,
    pub export_quality_small: &'static str,
    pub export_resolution: &'static str,
    pub export_framerate: &'static str,
    pub export_encoder: &'static str,
    pub export_original_suffix: &'static str,
    pub export_canvas_suffix: &'static str,
    pub export_recommended_suffix: &'static str,
    pub export_discord_label: &'static str,
    pub export_discord_empty_hint: &'static str,
    pub export_idle_default_hint: &'static str,
    pub export_done_title: &'static str,
    pub export_cancelled_msg: &'static str,
    pub export_gpu_failed_title: &'static str,
    pub export_gpu_ask_cpu: &'static str,
    pub export_gpu_ask_cpu_hevc: &'static str,
    pub export_confirm_cpu: &'static str,
    pub export_error_title: &'static str,
    pub export_open_folder: &'static str,
    pub export_start_btn: &'static str,
    pub export_err_no_ffmpeg: &'static str,
    pub export_err_empty_timeline: &'static str,
    pub export_err_no_title: &'static str,
    pub export_err_no_dir: &'static str,
    pub export_err_invalid_path: &'static str,
    pub export_err_no_gpu: &'static str,
    pub export_err_empty_range: &'static str,
    pub export_err_clip_not_found: &'static str,
    pub export_scope_label: &'static str,
    pub export_scope_full: &'static str,
    pub export_scope_range: &'static str,
    pub export_scope_clip: &'static str,
    pub export_scope_isolated: &'static str,
    pub export_scope_range_empty_tip: &'static str,
    pub export_status_preparing: &'static str,

    // Help & About modal
    pub help_title: &'static str,
    pub help_tab_shortcuts: &'static str,
    pub help_tab_about: &'static str,
    pub help_about_desc: &'static str,
    pub help_about_license: &'static str,
    pub help_about_stack: &'static str,
    pub help_sc_play_pause: &'static str,
    pub help_sc_jkl: &'static str,
    pub help_sc_step: &'static str,
    pub help_sc_step_10: &'static str,
    pub help_sc_home_end: &'static str,
    pub help_sc_edit_points: &'static str,
    pub help_sc_split: &'static str,
    pub help_sc_trim_q: &'static str,
    pub help_sc_trim_w: &'static str,
    pub help_sc_delete: &'static str,
    pub help_sc_ripple_delete: &'static str,
    pub help_sc_undo_redo: &'static str,
    pub help_sc_copy_paste: &'static str,
    pub help_sc_copy_paste_attrs: &'static str,
    pub help_sc_range: &'static str,
    pub help_sc_marker: &'static str,
    pub help_sc_zoom_fit: &'static str,
    pub help_sc_save: &'static str,
    pub help_sc_prefs: &'static str,
    pub help_sc_help: &'static str,
    pub help_key_space: &'static str,
    pub help_key_left_right: &'static str,
    pub help_key_shift_left_right: &'static str,
    pub help_key_up_down: &'static str,
    pub help_key_home_end: &'static str,
    pub help_key_del: &'static str,
    pub help_key_shift_del: &'static str,
}

impl Strings {
    pub fn fmt_drop_files(&self, count: usize) -> String {
        if count == 1 {
            self.drop_one_file.to_string()
        } else {
            match self.tab_media {
                "Media" => format!("Drop {count} files here"),
                _ => format!("Suelta {count} archivos aquí"),
            }
        }
    }

    pub fn fmt_loading(&self, count: usize) -> String {
        match self.tab_media {
            "Media" => format!("Loading {count}..."),
            _ => format!("Cargando {count}..."),
        }
    }

    pub fn fmt_loading_files(&self, count: usize) -> String {
        match self.tab_media {
            "Media" => format!("Loading {count} file(s)..."),
            _ => format!("Cargando {count} archivo(s)..."),
        }
    }

    pub fn fmt_missing_banner(&self, count: usize) -> String {
        match self.tab_media {
            "Media" => format!("{count} missing media file(s) · Use \"Relocate...\" to relink"),
            _ => format!("{count} medio(s) faltante(s) · Usa \"Reubicar...\" para reconectar"),
        }
    }

    pub fn fmt_clips_count(&self, visible: usize, total: usize, selected: usize) -> String {
        let base = if visible == total {
            format!("{total} clips")
        } else {
            format!("{visible}/{total} clips")
        };
        if selected == 0 {
            base
        } else {
            match self.tab_media {
                "Media" => format!("{base} · {selected} selected"),
                _ => format!("{base} · {selected} seleccionados"),
            }
        }
    }

    pub fn fmt_delete_selected_media(&self, count: usize) -> String {
        match self.tab_media {
            "Media" => format!("Delete {count} selected clips"),
            _ => format!("Eliminar {count} clips seleccionados"),
        }
    }

    pub fn fmt_missing_export_error(&self, count: usize, names: &str, extra: usize) -> String {
        let suffix = if extra > 0 {
            match self.tab_media {
                "Media" => format!(" (+{extra} more)"),
                _ => format!(" (+{extra} más)"),
            }
        } else {
            String::new()
        };
        match self.tab_media {
            "Media" => format!(
                "{count} file(s) used in the timeline are missing: {names}{suffix}. Relocate them in Media before exporting."
            ),
            _ => format!(
                "Faltan {count} archivo(s) usados en la timeline: {names}{suffix}. Reubícalos en Medios antes de exportar."
            ),
        }
    }

    pub fn fmt_export_done(&self, size_suffix: &str) -> String {
        format!("{}{}", self.export_done_title, size_suffix)
    }

    pub fn fmt_discord_plan(&self, video_kbps: u32, audio_kbps: u32, w: u32, h: u32) -> String {
        match self.tab_media {
            "Media" => format!(
                "Only if over 20 MB: ~{video_kbps} kbps video + {audio_kbps} kbps audio ({w}x{h})."
            ),
            _ => format!(
                "Solo si supera 20 MB: ~{video_kbps} kbps video + {audio_kbps} kbps audio ({w}x{h})."
            ),
        }
    }

    pub fn fmt_hw_detected(&self, label: &str, threads: usize) -> String {
        match self.tab_media {
            "Media" => format!("Auto-detected: {label} · CPU {threads} threads"),
            _ => format!("Auto-detectado: {label} · CPU {threads} hilos"),
        }
    }

    pub fn fmt_hw_no_gpu(&self, threads: usize) -> String {
        match self.tab_media {
            "Media" => format!("No compatible GPU · CPU {threads} threads (will ask first)"),
            _ => format!("Sin GPU compatible · CPU {threads} hilos (se pedirá confirmación)"),
        }
    }

    pub fn fmt_range_tooltip(&self, in_tc: &str, out_tc: &str) -> String {
        match self.tab_media {
            "Media" => format!("Export range: {in_tc} – {out_tc} (click to clear)"),
            _ => format!("Rango de exportación: {in_tc} – {out_tc} (clic para limpiar)"),
        }
    }

    pub fn fmt_preview_vol_tip(&self, pct: f32) -> String {
        match self.tab_media {
            "Media" => format!("Preview volume: {pct:.0}%"),
            _ => format!("Volumen de preview: {pct:.0}%"),
        }
    }

    pub fn fmt_volume_drag(&self, volume: f32) -> String {
        let pct = (volume * 100.0).round();
        let db_str = if volume <= 0.001 {
            "-∞ dB".to_string()
        } else {
            let mut db = 20.0 * volume.log10();
            if db.abs() < 0.05 {
                db = 0.0;
            }
            if db == 0.0 {
                "0.0 dB".to_string()
            } else {
                format!("{db:+.1} dB")
            }
        };
        format!("{pct:.0}% ({db_str})")
    }

    pub fn fmt_export_dest(&self, path: &str) -> String {
        match self.tab_media {
            "Media" => format!("Destination: {path}"),
            _ => format!("Destino: {path}"),
        }
    }

    pub fn fmt_whisper_done(&self, count: usize) -> String {
        match self.tab_media {
            "Media" => format!("Generated {count} subtitle cue(s)."),
            _ => format!("Se generaron {count} subtítulo(s)."),
        }
    }
}

pub fn strings(lang: Language) -> &'static Strings {
    match lang {
        Language::En => &en::EN,
        Language::Es => &es::ES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_default_and_serde() {
        assert_eq!(Language::default(), Language::En);
        let en_json = serde_json::to_string(&Language::En).unwrap();
        let es_json = serde_json::to_string(&Language::Es).unwrap();
        assert_eq!(serde_json::from_str::<Language>(&en_json).unwrap(), Language::En);
        assert_eq!(serde_json::from_str::<Language>(&es_json).unwrap(), Language::Es);
        assert_ne!(strings(Language::En).tab_media, strings(Language::Es).tab_media);
        assert!(!strings(Language::En).export_folder_hint.contains("Videos y Clips"));
        assert!(!strings(Language::Es).export_folder_hint.contains("Videos y Clips"));
    }
}
