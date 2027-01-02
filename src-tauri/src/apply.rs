use crate::drop_zone::TauriDropZone;
use aircraft_types::logger::LogMessage;
use share::config::ConfigManager;
use share::logger::Logger;
use share::manager::drop_target_manager::{DropTarget, DropTargetManager};
use share::manager::server_manager::ServerManager;
use share::task_proxy::get_http_client;
use std::{path::PathBuf, sync::Arc, sync::Mutex};
use tauri::{App, Emitter, Manager};

#[derive(Clone, serde::Serialize)]
struct ParseFileEvent {
    path: String,
}

pub fn apply(app: &mut App) {
    // 获取 app_data 目录
    let app_data_dir = app
        .path()
        .app_data_dir()
        .expect("failed to get app data dir");

    // 获取 app_log 目录
    let app_log_dir = app_data_dir.join("logs");
    // 初始化 logger，传入必要的路径参数
    let logger = Arc::new(Mutex::new(Logger::new(
        PathBuf::from(app_log_dir),
        "aircraft", // app数据目录
        true,       // 日志目录
        true,
    )));
    let log_tx = logger.lock().unwrap().log_tx.clone();
    app.manage(logger);

    // 拖拽承接窗口：确认拖拽后记录日志，按目标框分派上传或解析。
    let confirm_log_tx = log_tx.clone();
    let handle = app.handle().clone();
    let on_confirm: Arc<dyn Fn(Vec<String>, DropTarget) + Send + Sync> =
        Arc::new(move |files: Vec<String>, target: DropTarget| {
            let send_log = |level: &str, message: String| {
                let _ = confirm_log_tx.send(LogMessage {
                    time_stamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                    level: level.to_string(),
                    message,
                });
            };
            match target {
                DropTarget::Upload => {
                    send_log(
                        "INFO",
                        format!(
                            "[拖放目标] 确认收到 {} 个文件:\n{}",
                            files.len(),
                            files.join("\n")
                        ),
                    );
                    let Some(client) = get_http_client() else {
                        send_log("ERROR", "[拖放目标] 服务器未就绪，跳过上传".to_string());
                        return;
                    };
                    // on_confirm 运行在拖拽会话的纯线程上，需自带 current_thread runtime。
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(e) => {
                            send_log("ERROR", format!("[拖放目标] 创建 runtime 失败: {}", e));
                            return;
                        }
                    };
                    let _ = rt.block_on(client.post_file_from_file_list(files));
                }
                DropTarget::Parse => {
                    let Some(path) = files.first().cloned() else {
                        return;
                    };
                    if files.len() > 1 {
                        send_log(
                            "WARN",
                            format!(
                                "[拖放目标] 解析只处理第一个文件，已忽略其余 {} 个",
                                files.len() - 1
                            ),
                        );
                    }
                    send_log("INFO", format!("[拖放目标] 解析请求: {}", path));
                    if let Some(win) = handle.get_webview_window("main") {
                        if win.is_minimized().unwrap_or(false) {
                            let _ = win.unminimize();
                        }
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                    let _ = handle.emit("parse-file", ParseFileEvent { path });
                }
            }
        });
    let drop_target_manager = DropTargetManager::new(
        Arc::new(TauriDropZone::new(app.handle().clone())),
        on_confirm,
    );
    drop_target_manager.start();
    app.manage(drop_target_manager);

    let config = ConfigManager::get_config();
    let server_manager = ServerManager::new(config.server, log_tx.clone(), config.llm);
    server_manager.start();
    app.manage(server_manager);
}
