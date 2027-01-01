#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![cfg_attr(test, allow(dead_code, unused_imports))]

mod agent;
mod app;
mod command_error;
mod db;
mod docker;
mod git;
mod jira;
mod locale;
mod http;
mod notes;
mod off_main_thread;
mod pty;
mod review;
mod scripts;
mod vault;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::Manager;

#[cfg(not(test))]
fn main() {
    let context = tauri::generate_context!();
    #[cfg(all(feature = "e2e", target_os = "macos"))]
    let context = {
        let mut context = context;
        for window in &mut context.config_mut().app.windows {
            window.data_store_identifier = Some([
                183, 46, 91, 12, 231, 95, 74, 90, 166, 211, 22, 73, 194, 8, 117, 49,
            ]);
        }
        context
    };
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    // The embedded WebDriver is test-only. Production bundles are built
    // without the `e2e` feature and expose no automation server.
    #[cfg(feature = "e2e")]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());
    builder
        .setup(|app| {
            // Terminals live in the bento-daemon; connect and forward its output.
            {
                let pty_manager = app.state::<Arc<pty::PtyManager>>().inner().clone();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = pty_manager.connect(handle).await {
                        eprintln!("bento: bento-daemon not reachable ({error}); start it to use terminals");
                    }
                });
            }
            #[cfg(target_os = "macos")]
            app::menu::install_menu(app)?;
            #[cfg(target_os = "macos")]
            if let Err(error) = app::global_hotkey::register(app.handle()) {
                eprintln!("bento: global hotkey not registered ({error})");
            }
            if let Some(window) = app.get_webview_window("main") {
                let manager = app.state::<agent::AgentManager>().inner().clone();
                // The daemon is left running on close: the CLI and the phone
                // keep using its terminals, and the next launch reattaches.
                let closing = Arc::new(AtomicBool::new(false));
                let close_window = window.clone();
                let fit_window = window.clone();
                window.clone().on_window_event(move |event| {
                    // A display plugged in or removed can leave the window bigger
                    // than its screen; refit it when it changes screen or comes back.
                    let changed_screen_or_came_back = matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Focused(true));
                    if changed_screen_or_came_back {
                        app::window_fit::keep_on_screen(&fit_window);
                    }
                    let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
                    if closing.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    api.prevent_close();
                    let manager = manager.clone();
                    let window = close_window.clone();
                    tauri::async_runtime::spawn(async move {
                        agent::cancel_all(&manager).await;
                        let _ = window.close();
                    });
                });
            }
            Ok(())
        })
        .manage(Arc::new(pty::PtyManager::default()))
        .manage(agent::AgentManager::default())
        .manage(app::web_panel::WebPanelState::default())
        .manage(docker::LogStreams::default())
        .manage(app::system_metrics::SystemMetricsState::default())
        .manage(vault::VaultState(std::sync::Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            http::http_get,
            http::http_request,
            http::http_fetch_base64,
            app::app_identifier,
            app::system_metrics::app_memory_usage,
            app::frame_trace::frame_trace_enabled,
            app::frame_trace::frame_trace_write,
            agent::start_agent,
            agent::cancel_agent,
            agent::sessions::agent_resume_line,
            agent::sessions::agent_resumable_session,
            agent::sessions::agent_failover,
            agent::history::agent_history_load,
            agent::history::agent_history_save,
            agent::history::agent_history_clear,
            review::review_checkpoint_get,
            review::review_moved_on,
            review::review_checkpoints_list,
            review::terminal_profiles_get,
            review::terminal_profiles_set,
            review::task_repos_get,
            review::review_is_repo,
            review::task_repos_set,
            review::task_repos_add,
            review::task_repos_remove,
            review::review_viewed_get,
            review::review_file_filter,
            review::review_file_tree,
            review::review_default_base,
            review::git_patch_files,
            review::diff_files::git_diff_files,
            review::diff_files::git_ref_diff_files,
            review::diff_files::git_review_worktree_diff_files,
            review::review_resolved_comments,
            review::review_viewed_set,
            review::review_context_get,
            review::review_pr_threads,
            review::review_pr_thread_resolve,
            review::review_checkpoint_delete,
            review::review_build_document,
            review::review_follow_up_session,
            review::review_build_overview,
            review::review_is_retryable,
            review::project_settings_get,
            review::project_settings_set,
            review::rules_list,
            review::rules_get,
            review::rules_save,
            review::rules_delete,
            review::rules_tree,
            review::rules_choose,
            review::rules_apply_open,
            app::workspace_io::workspace_load,
            app::workspace_io::workspace_save,
            app::workspace_io::workspace_reset,
            app::settings::settings_get,
            app::settings::settings_set,
            pty::pty_spawn,
            pty::pty_set_title,
            pty::pty_list,
            pty::task_scope,
            pty::pty_agent,
            pty::pty_write,
            pty::pty_seen,
            pty::task_agents,
            pty::task_overview,
            pty::pty_ack,
            pty::pty_resize,
            pty::pty_detach,
            pty::pty_follow,
            pty::pty_kill,
            pty::remote_start,
            pty::remote_stop,
            pty::remote_status,
            pty::tailscale_detect,
            app::traffic_lights::set_traffic_lights_visible,
            app::window_prefs::set_decorations,
            app::web_panel::web_panel_navigate,
            app::web_panel::web_panel_reload,
            app::web_panel::web_panel_inspect,
            app::web_panel::web_panel_set_hidden,
            app::web_sessions::web_sessions_prune,
            app::web_panel::web_panel_set_bounds,
            app::web_panel::web_panel_set_visible,
            app::web_panel::web_panel_close,
            app::web_panel::web_panel_close_all,
            agent::chat_history::chat_history_load,
            agent::chat_history::chat_history_save,
            locale::locale_get,
            locale::locale_set,
            notes::notes_list,
            notes::notes_listed,
            notes::notes_group,
            notes::notes_serialize,
            notes::notes_new_name,
            notes::notes_write,
            notes::notes_delete,
            scripts::list_scripts,
            db::query::db_sql_example,
            db::query::db_sql_relations,
            db::query::db_sql_join,
            db::query::db_sql_insert,
            db::query::db_sql_set_null,
            db::query::db_sql_prepare,
            db::db_servers,
            db::db_access,
            db::db_columns,
            db::mysql::db_docker_list_mysql,
            db::mongo::db_docker_list_mongo,
            db::mysql::db_docker_mysql_tables,
            db::mysql::db_docker_mysql_rows,
            db::mysql::db_docker_mysql_pk,
            db::mysql::db_docker_mysql_update,
            db::mysql::db_docker_mysql_delete,
            db::mysql::db_docker_mysql_query,
            db::mysql::db_docker_mysql_fks,
            db::mongo::db_docker_mongo_collections,
            db::mongo::db_docker_mongo_docs,
            db::mongo::db_docker_mongo_update,
            db::mongo::db_docker_mongo_delete,
            db::mongo::db_docker_mongo_query,
            db::mongo::db_docker_mongo_refs,
            db::postgres::db_docker_pg_databases,
            db::postgres::db_docker_pg_tables,
            db::postgres::db_docker_pg_rows,
            db::postgres::db_docker_pg_pk,
            db::postgres::db_docker_pg_update,
            db::postgres::db_docker_pg_delete,
            db::postgres::db_docker_pg_query,
            db::postgres::db_docker_pg_fks,
            db::redis::db_docker_redis_dbs,
            db::redis::db_docker_redis_keys,
            db::redis::db_docker_redis_value,
            db::redis::db_docker_redis_set,
            db::redis::db_docker_redis_hset,
            db::redis::db_docker_redis_ttl,
            db::redis::db_docker_redis_command,
            jira::jira_accounts_get,
            jira::jira_wiki_markdown,
            jira::jira_account_set,
            jira::jira_account_delete,
            jira::jira_search,
            jira::jira_issue_detail,
            jira::jira_comments,
            jira::jira_add_comment,
            jira::jira_set_description,
            jira::jira_set_estimate,
            jira::jira_transitions,
            jira::jira_apply_transition,
            jira::jira_move_to_lane,
            jira::jira_create,
            jira::jira_create_bulk,
            jira::jira_boards,
            jira::jira_board_columns,
            jira::jira_board_issues,
            jira::jira_board_view,
            jira::jira_assignees,
            jira::jira_browse_url,
            jira::jira_opening_account,
            jira::jira_chosen_board,
            jira::jira_choose,
            jira::jira_data_url,
            jira::jira_task_issue,
            review::run::review_follow,
            review::run::review_unfollow,
            review::run::review_ask,
            review::runs::review_start,
            review::runs::review_overview,
            review::runs::review_cancel,
            review::runs::review_relaunch,
            review::runs::review_dismiss,
            review::runs::review_forget_report,
            review::runs::review_runs_watch,
            vault::vault_exists,
            vault::vault_is_unlocked,
            vault::vault_setup,
            vault::vault_unlock,
            vault::vault_lock,
            vault::vault_list,
            vault::vault_add,
            vault::vault_delete,
            vault::vault_get_password,
            vault::vault_verify_password,
            vault::vault_update,
            docker::docker_list,
            docker::docker_task_containers,
            docker::docker_task_pages,
            docker::web_routes_get,
            docker::web_routes_set,
            docker::docker_groups,
            docker::docker_start,
            docker::docker_group_action,
            docker::docker_stop,
            docker::docker_restart,
            docker::docker_logs,
            docker::docker_stopped_reason,
            docker::docker_logs_follow,
            docker::docker_logs_stop,
            docker::docker_exec_argv,
            docker::isolate::docker_compose_isolate,
            docker::devcontainer::devcontainer_recipe_preview,
            docker::devcontainer::devcontainer_recipe_create,
            docker::devcontainer::devcontainer_recipe_git,
            docker::devcontainer::devcontainer_recipe_status,
            docker::devcontainer::devcontainer_isolate,
            docker::devcontainer::devcontainer_up,
            docker::devcontainer::devcontainer_pending,
            docker::devcontainer::devcontainer_prepared,
            docker::devcontainer::project_key_of,
            git::worktree::git_worktree_of_branch,
            docker::worktree_page_states,
            app::web_panel::web_normalize_url,
            app::web_panel::web_target_url,
            docker::docker_compose_logs,
            docker::worktree_own_names,
            docker::devcontainer::devcontainer_urls,
            docker::docker_compose_up,
            docker::docker_compose_down,
            git::worktree::git_worktree_list,
            git::worktree::git_task_worktrees,
            git::worktree::git_review_worktrees,
            git::worktree::review_worktree,
            git::status::git_status,
            git::status::git_rewrite_preflight,
            git::branches::git_default_branch,
            git::branches::git_remote_branches,
            git::branches::git_review_branches,
            git::branches::review_branch_for,
            git::git_current_branch,
            git::log::git_ref_diff,
            git::log::git_rev_parse,
            git::pr::gh_pr_view_branch,
            git::pr::gh_pr_check_report,
            git::pr::gh_pr_diff_number,
            git::pr::gh_pr_comment,
            git::pr::gh_pr_inline_comment,
            git::pr::gh_pr_list_open,
            git::pr::gh_pr_conversation,
            git::pr::gh_pr_list_comments,
            git::pr::gh_pr_update_comment,
            git::pr::gh_pr_delete_comment,
            git::pr::gh_pr_reply_comment,
            git::pr::gh_pr_submit_review,
            git::worktree::git_worktree_add,
            git::worktree::task_delete,
            git::worktree::task_new,
            git::sync::git_sync,
            git::status::git_diff,
            git::status::git_changed_files_of,
            git::status::task_badges,
            git::status::task_filter,
            git::status::task_progress,
            git::commit::git_build_patch,
            git::commit::git_parse_file_patch,
            git::commit::git_diff_lines,
            git::commit::git_diff_split_rows,
            git::commit::git_commit,
            git::commit::git_fixup,
            git::sync::git_push,
            git::sync::git_upstream_status,
            git::sync::git_fetch_info,
            git::backup::git_backup_status,
            git::backup::git_backup_list,
            git::backup::git_backup_diff,
            git::backup::git_restore_backup,
            git::operations::git_operations,
            git::operations::git_operation_record,
            git::operations::git_operations_clear,
            git::sync::git_ahead_behind,
            git::pr::git_create_pr,
            git::commit::git_branch_rename,
            git::log::git_log,
            git::log::git_graph,
            git::log::git_rebase_log,
            git::log::git_merge_log,
            git::pr::git_pr_status,
            git::rebase::git_rebase_start,
            git::rebase::git_rebase_preview,
            git::rebase::git_rebase_preserve_merges,
            git::rebase::git_rebase_continue,
            git::rebase::git_rebase_abort,
            git::rebase::git_rebase_split,
            git::rebase::git_rebase_status,
            git::log::git_show_files,
            git::log::git_show_commit_diff,
            git::log::git_show_file,
            git::recommend::git_recommend_commits,
            git::recommend::git_blame_recommend,
            git::recommend::git_fixup_targets,
            git::status::git_conflicted_files,
            git::edit::git_resolve_conflict,
            git::edit::git_add_files,
            git::edit::conflict_hunks,
            git::edit::conflict_rebuild,
            git::edit::git_read_file,
            git::edit::git_write_file,
            git::edit::git_reset,
            git::edit::open_in_editor,
            docker::docker_error_lines,
            docker::docker_compose_logs_follow,
            docker::docker_compose_logs_stop,
        ])
        .run(context)
        .expect("error while running tauri application");
}

// Unit tests exercise the command modules directly and do not need a desktop
// runtime or compiled frontend assets. Keeping this entry point asset-free
// makes `cargo test` work in a clean checkout before `npm run build`.
#[cfg(test)]
fn main() {}
