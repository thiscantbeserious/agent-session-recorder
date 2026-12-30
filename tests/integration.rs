//! Integration tests for AGR library modules

#[macro_use]
#[path = "integration/helpers/mod.rs"]
pub mod helpers;

#[path = "integration/shell/mod.rs"]
mod shell;

#[path = "integration/asciicast_test.rs"]
mod asciicast_test;

#[path = "integration/backup_gzip_test.rs"]
mod backup_gzip_test;

#[path = "integration/branding_test.rs"]
mod branding_test;

#[path = "integration/cleaner_test.rs"]
mod cleaner_test;

#[path = "integration/codec_size_test.rs"]
mod codec_size_test;
#[path = "integration/codec_test.rs"]
mod codec_test;

#[path = "integration/config_migrate_edge_test.rs"]
mod config_migrate_edge_test;
#[path = "integration/config_migrate_test.rs"]
mod config_migrate_test;

#[path = "integration/dependency_features_test.rs"]
mod dependency_features_test;

#[path = "integration/config_test.rs"]
mod config_test;

#[path = "integration/filename_test.rs"]
mod filename_test;

#[path = "integration/markers_test.rs"]
mod markers_test;

#[path = "integration/recording_test.rs"]
mod recording_test;

#[path = "integration/shell_test.rs"]
mod shell_test;

#[path = "integration/storage_list_test.rs"]
mod storage_list_test;

#[path = "integration/storage_stats_test.rs"]
mod storage_stats_test;

#[path = "integration/storage_lookup_test.rs"]
mod storage_lookup_test;
#[path = "integration/storage_orphans_test.rs"]
mod storage_orphans_test;

#[path = "integration/storage_import_security_test.rs"]
mod storage_import_security_test;
#[path = "integration/storage_import_test.rs"]
mod storage_import_test;

#[path = "integration/storage_import_gzip_test.rs"]
mod storage_import_gzip_test;

#[path = "integration/snapshot_tui_explorer_test.rs"]
mod snapshot_tui_explorer_test;
#[path = "integration/snapshot_tui_import_test.rs"]
mod snapshot_tui_import_test;
#[path = "integration/snapshot_tui_modals_test.rs"]
mod snapshot_tui_modals_test;
#[path = "integration/snapshot_tui_test.rs"]
mod snapshot_tui_test;

#[path = "integration/snapshot_cli_test.rs"]
mod snapshot_cli_test;

#[path = "integration/snapshot_completions_test.rs"]
mod snapshot_completions_test;

#[path = "integration/play_test.rs"]
mod play_test;

#[path = "integration/cli_gzip_test.rs"]
mod cli_gzip_test;

#[path = "integration/preview_test.rs"]
mod preview_test;

#[path = "integration/snapshot_terminal_test.rs"]
mod snapshot_terminal_test;

#[path = "integration/terminal_events_test.rs"]
mod terminal_events_test;

#[path = "integration/transcript_ledger_retire_test.rs"]
mod transcript_ledger_retire_test;

#[path = "integration/transcript_ledger_chrome_output_test.rs"]
mod transcript_ledger_chrome_output_test;

#[path = "integration/transcript_block_id_gap_test.rs"]
mod transcript_block_id_gap_test;
#[path = "integration/transcript_block_id_test.rs"]
mod transcript_block_id_test;

#[path = "integration/transcript_ledger_glue_test.rs"]
mod transcript_ledger_glue_test;

#[path = "integration/transcript_ledger_loss_test.rs"]
mod transcript_ledger_loss_test;

#[path = "integration/transcript_drop_holder_test.rs"]
mod transcript_drop_holder_test;

#[path = "integration/transcript_ledger_vanish_test.rs"]
mod transcript_ledger_vanish_test;

#[path = "integration/transcript_ledger_window_test.rs"]
mod transcript_ledger_window_test;

#[path = "integration/transcript_agnostic_test.rs"]
mod transcript_agnostic_test;

#[path = "integration/transcript_ledger_test.rs"]
mod transcript_ledger_test;

#[path = "integration/transcript_ledger_gaps_test.rs"]
mod transcript_ledger_gaps_test;

#[path = "integration/transcript_blink_test.rs"]
mod transcript_blink_test;
#[path = "integration/transcript_burst_test.rs"]
mod transcript_burst_test;
#[path = "integration/transcript_frame_complete_test.rs"]
mod transcript_frame_complete_test;
#[path = "integration/transcript_queue_colour_test.rs"]
mod transcript_queue_colour_test;
#[path = "integration/transcript_replay_test.rs"]
mod transcript_replay_test;

#[path = "integration/transcript_fullscreen_test.rs"]
mod transcript_fullscreen_test;

#[path = "integration/transcript_overlay_test.rs"]
mod transcript_overlay_test;

#[path = "integration/transcript_overlay_kinds_test.rs"]
mod transcript_overlay_kinds_test;

#[path = "integration/transcript_overlay_known_test.rs"]
mod transcript_overlay_known_test;

#[path = "integration/transcript_canvas_known_test.rs"]
mod transcript_canvas_known_test;

#[path = "integration/transcript_overlay_cover_test.rs"]
mod transcript_overlay_cover_test;
#[path = "integration/transcript_overlay_drop_test.rs"]
mod transcript_overlay_drop_test;
#[path = "integration/transcript_overlay_scroll_test.rs"]
mod transcript_overlay_scroll_test;
#[path = "integration/transcript_overlay_store_test.rs"]
mod transcript_overlay_store_test;
#[path = "integration/transcript_scrollback_redraw_test.rs"]
mod transcript_scrollback_redraw_test;

#[path = "integration/transcript_skipped_strip_test.rs"]
mod transcript_skipped_strip_test;
#[path = "integration/transcript_store_key_test.rs"]
mod transcript_store_key_test;

#[path = "integration/transcript_inline_sticky_test.rs"]
mod transcript_inline_sticky_test;
#[path = "integration/transcript_inline_time_test.rs"]
mod transcript_inline_time_test;

#[path = "integration/transcript_real_counts_test.rs"]
mod transcript_real_counts_test;

#[path = "integration/transcript_accounting_test.rs"]
mod transcript_accounting_test;

#[path = "integration/transcript_claude_capture_test.rs"]
mod transcript_claude_capture_test;
#[path = "integration/transcript_claude_chrome_test.rs"]
mod transcript_claude_chrome_test;

#[path = "integration/live_check_test.rs"]
mod live_check_test;

#[path = "integration/transcript_check_command_test.rs"]
mod transcript_check_command_test;
#[path = "integration/transcript_check_test.rs"]
mod transcript_check_test;

#[path = "integration/transcript_check_session_test.rs"]
mod transcript_check_session_test;
#[path = "integration/transcript_check_thinking_test.rs"]
mod transcript_check_thinking_test;
#[path = "integration/transcript_check_true_end_test.rs"]
mod transcript_check_true_end_test;

#[path = "integration/transcript_thinking_summary_test.rs"]
mod transcript_thinking_summary_test;

#[path = "integration/transcript_monitor_event_test.rs"]
mod transcript_monitor_event_test;

#[path = "integration/transcript_check_wrap_test.rs"]
mod transcript_check_wrap_test;

#[path = "integration/transcript_cli_test.rs"]
mod transcript_cli_test;

#[path = "integration/transcript_no_turns_test.rs"]
mod transcript_no_turns_test;

#[path = "integration/transcript_claude_nearmiss_test.rs"]
mod transcript_claude_nearmiss_test;

#[path = "integration/transcript_claude_rows_test.rs"]
mod transcript_claude_rows_test;

#[path = "integration/transcript_chrome_table_test.rs"]
mod transcript_chrome_table_test;

#[path = "integration/transcript_claude_spinner_grammar_test.rs"]
mod transcript_claude_spinner_grammar_test;

#[path = "integration/transcript_claude_parse_test.rs"]
mod transcript_claude_parse_test;

#[path = "integration/transcript_entry_test.rs"]
mod transcript_entry_test;

#[path = "integration/transform_test.rs"]
mod transform_test;

#[path = "integration/transform_roundtrip_test.rs"]
mod transform_roundtrip_test;

#[path = "integration/transform_lock_test.rs"]
mod transform_lock_test;

#[path = "integration/transform_ops_test.rs"]
mod transform_ops_test;

#[path = "integration/transform_ops_backup_test.rs"]
mod transform_ops_backup_test;

#[path = "integration/transform_ops_cleanup_test.rs"]
mod transform_ops_cleanup_test;

#[path = "integration/terminal_test.rs"]
mod terminal_test;

#[path = "integration/terminal_row_marks_test.rs"]
mod terminal_row_marks_test;

#[path = "integration/terminal_cursor_test.rs"]
mod terminal_cursor_test;

#[path = "integration/terminal_scroll_test.rs"]
mod terminal_scroll_test;

#[path = "integration/terminal_editing_test.rs"]
mod terminal_editing_test;

#[path = "integration/terminal_style_test.rs"]
mod terminal_style_test;

#[path = "integration/snapshot_player_test.rs"]
mod snapshot_player_test;

#[path = "integration/resize_stress_test.rs"]
mod resize_stress_test;

#[path = "integration/clipboard_test.rs"]
mod clipboard_test;

#[path = "integration/clipboard_gzip_test.rs"]
mod clipboard_gzip_test;

#[path = "integration/copy_test.rs"]
mod copy_test;

#[path = "integration/analyzer_content_test.rs"]
mod analyzer_content_test;

#[path = "integration/lock_test.rs"]
mod lock_test;

#[path = "integration/file_explorer_test.rs"]
mod file_explorer_test;

#[path = "integration/process_guard_test.rs"]
mod process_guard_test;

#[path = "integration/import_paste_test.rs"]
mod import_paste_test;
#[path = "integration/import_test.rs"]
mod import_test;

#[path = "integration/terminal_transform_test.rs"]
mod terminal_transform_test;

#[path = "integration/dedupe_transform_test.rs"]
mod dedupe_transform_test;

#[path = "integration/content_cleaner_test.rs"]
mod content_cleaner_test;

#[path = "integration/aggressive_similarity_test.rs"]
mod aggressive_similarity_test;
#[path = "integration/aggressive_transform_test.rs"]
mod aggressive_transform_test;

#[path = "integration/analyzer_service_test.rs"]
mod analyzer_service_test;

#[path = "integration/player_loop_test.rs"]
mod player_loop_test;

#[path = "integration/cleanup_draw_test.rs"]
mod cleanup_draw_test;

#[path = "integration/migrate_test.rs"]
mod migrate_test;

#[path = "integration/cli_parse_more_test.rs"]
mod cli_parse_more_test;
#[path = "integration/cli_parse_test.rs"]
mod cli_parse_test;

#[path = "integration/compress_test.rs"]
mod compress_test;

#[path = "integration/cli_compress_test.rs"]
mod cli_compress_test;

#[path = "integration/cli_offer_test.rs"]
mod cli_offer_test;

// CLI colour decision
#[path = "integration/cli_color_test.rs"]
mod cli_color_test;

#[path = "integration/sync_engine_pack_test.rs"]
mod sync_engine_pack_test;

#[path = "integration/sync_engine_multi_test.rs"]
mod sync_engine_multi_test;

#[path = "integration/sync_status_format_test.rs"]
mod sync_status_format_test;

#[path = "integration/sync_output_test.rs"]
mod sync_output_test;

#[path = "integration/sync_setup_test.rs"]
mod sync_setup_test;

#[path = "integration/state_update_test.rs"]
mod state_update_test;

#[path = "integration/sync_auto_child_test.rs"]
mod sync_auto_child_test;

#[path = "integration/sync_plan_test.rs"]
mod sync_plan_test;

#[path = "integration/cli_sync_parse_test.rs"]
mod cli_sync_parse_test;

#[path = "integration/cli_sync_delete_test.rs"]
mod cli_sync_delete_test;

#[path = "integration/cli_sync_push_pull_test.rs"]
mod cli_sync_push_pull_test;

#[path = "integration/cli_sync_status_test.rs"]
mod cli_sync_status_test;

#[path = "integration/cli_sync_test.rs"]
mod cli_sync_test;

#[path = "integration/sync_queue_test.rs"]
mod sync_queue_test;

#[path = "integration/sync_pack_merge_test.rs"]
mod sync_pack_merge_test;

#[path = "integration/sync_pack_stream_test.rs"]
mod sync_pack_stream_test;

#[path = "integration/sync_runner_test.rs"]
mod sync_runner_test;

#[path = "integration/sync_pack_repo_test.rs"]
mod sync_pack_repo_test;

#[path = "integration/sync_pack_repo_cap_test.rs"]
mod sync_pack_repo_cap_test;

#[path = "integration/sync_pack_repo_dir_test.rs"]
mod sync_pack_repo_dir_test;

#[path = "integration/sync_pack_repo_fits_test.rs"]
mod sync_pack_repo_fits_test;

#[path = "integration/sync_pack_migrate_test.rs"]
mod sync_pack_migrate_test;

#[path = "integration/sync_pack_migrate_moving_test.rs"]
mod sync_pack_migrate_moving_test;

#[path = "integration/sync_pack_migrate_report_test.rs"]
mod sync_pack_migrate_report_test;

#[path = "integration/sync_pack_repo_legacy_test.rs"]
mod sync_pack_repo_legacy_test;

#[path = "integration/sync_pack_repo_read_test.rs"]
mod sync_pack_repo_read_test;

#[path = "integration/sync_pack_repo_report_test.rs"]
mod sync_pack_repo_report_test;

#[path = "integration/sync_pack_repo_retry_test.rs"]
mod sync_pack_repo_retry_test;

#[path = "integration/sync_pack_repo_session_test.rs"]
mod sync_pack_repo_session_test;

#[path = "integration/sync_store_contract_test.rs"]
mod sync_store_contract_test;

#[path = "integration/sync_store_error_test.rs"]
mod sync_store_error_test;

#[path = "integration/sync_store_gist_test.rs"]
mod sync_store_gist_test;

#[path = "integration/sync_store_gist_append_test.rs"]
mod sync_store_gist_append_test;

#[path = "integration/sync_store_gist_cache_test.rs"]
mod sync_store_gist_cache_test;

#[path = "integration/analyze_options_test.rs"]
mod analyze_options_test;

#[path = "integration/analyze_rename_test.rs"]
mod analyze_rename_test;

#[path = "integration/config_migrate_sections_test.rs"]
mod config_migrate_sections_test;

#[path = "integration/sync_blob_kat_test.rs"]
mod sync_blob_kat_test;

#[path = "integration/sync_blob_stream_test.rs"]
mod sync_blob_stream_test;

#[path = "integration/sync_blob_test.rs"]
mod sync_blob_test;

#[path = "integration/sync_layer_test.rs"]
mod sync_layer_test;

#[path = "integration/sync_gist_legacy_test.rs"]
mod sync_gist_legacy_test;

#[path = "integration/sync_scan_path_test.rs"]
mod sync_scan_path_test;

#[path = "integration/tui_cleanup_app_test.rs"]
mod tui_cleanup_app_test;

#[path = "integration/tui_list_app_render_test.rs"]
mod tui_list_app_render_test;

#[path = "integration/tui_list_app_test.rs"]
mod tui_list_app_test;

#[path = "integration/sync_confirm_test.rs"]
mod sync_confirm_test;

#[path = "integration/sync_select_test.rs"]
mod sync_select_test;

#[path = "integration/sync_pack_rules_test.rs"]
mod sync_pack_rules_test;

#[path = "integration/sync_decide_test.rs"]
mod sync_decide_test;

#[path = "integration/sync_store_memory_test.rs"]
mod sync_store_memory_test;

#[path = "integration/sync_pack_index_test.rs"]
mod sync_pack_index_test;

#[path = "integration/sync_format_status_test.rs"]
mod sync_format_status_test;

#[path = "integration/sync_format_summary_test.rs"]
mod sync_format_summary_test;

#[path = "integration/sync_store_dir_test.rs"]
mod sync_store_dir_test;

#[path = "integration/sync_engine_index_test.rs"]
mod sync_engine_index_test;

#[path = "integration/sync_pack_prune_plan_test.rs"]
mod sync_pack_prune_plan_test;

#[path = "integration/sync_pack_prune_run_test.rs"]
mod sync_pack_prune_run_test;

#[path = "integration/sync_pack_prune_orphans_test.rs"]
mod sync_pack_prune_orphans_test;

#[path = "integration/release_workflow_test.rs"]
mod release_workflow_test;

#[path = "integration/update_version_test.rs"]
mod update_version_test;

#[path = "integration/update_platform_test.rs"]
mod update_platform_test;

#[path = "integration/update_release_test.rs"]
mod update_release_test;

#[path = "integration/update_fetch_test.rs"]
mod update_fetch_test;

#[path = "integration/update_install_test.rs"]
mod update_install_test;

#[path = "integration/update_cli_test.rs"]
mod update_cli_test;

#[path = "integration/transcript_check_missing_test.rs"]
mod transcript_check_missing_test;
#[path = "integration/transcript_gate_listing_test.rs"]
mod transcript_gate_listing_test;
#[path = "integration/update_boundary_test.rs"]
mod update_boundary_test;

#[path = "integration/transcript_same_row_test.rs"]
mod transcript_same_row_test;

#[path = "integration/transcript_progress_page_test.rs"]
mod transcript_progress_page_test;
