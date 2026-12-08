use crate::config::ConfigManager;
use crate::manager::batch_rename_watcher::BatchRenameWatcherManager;
use crate::manager::clipboard_snapshot_manager::ClipboardSnapshotManager;
use crate::manager::hotkey_manager::HotkeyManager;
use crate::utils::uploader::FileManager;
use aircraft_types::logger::LogMessage;
use http_client::HttpClient;
use pdf_parser::pdf_ocr::PdfOcrService;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use tokio::sync::watch;
pub mod http_client;
pub mod webhook;
use crate::utils::popup_message;
pub use http_client::LOGIN_STATUS;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// 全局共享的 HttpClient 句柄：供热键、拖拽等进程内触发点直接调用上传逻辑，
/// 避免经 loopback HTTP 自调。服务器重启时替换为新实例。
static CLIENT: RwLock<Option<Arc<HttpClient>>> = RwLock::new(None);

pub fn get_http_client() -> Option<Arc<HttpClient>> {
    CLIENT.read().unwrap().clone()
}

pub async fn run(mut shutdown_rx: watch::Receiver<bool>, log_tx: Sender<LogMessage>) -> Result<()> {
    let config = ConfigManager::get_config();
    let client = Arc::new(HttpClient::new(
        config.server.base_url.clone(),
        log_tx.clone(),
        popup_message,
    ));
    *CLIENT.write().unwrap() = Some(client.clone());
    client.log("INFO", "开始运行").await;

    let webhook_client = client.clone();
    let file_manager = Arc::new(FileManager::new());
    let hotkey_manager = Arc::new(HotkeyManager::new(
        crate::config::ConfigManager::get_config().hotkey,
        log_tx.clone(),
        client.clone(),
    ));
    hotkey_manager.start();
    let clipboard_snapshot_manager = Arc::new(ClipboardSnapshotManager::new());
    clipboard_snapshot_manager.start();
    let batch_rename_watcher = Arc::new(BatchRenameWatcherManager::new(
        config.other.batch_rename_watch_enabled,
        config.other.batch_rename_watch_dir.clone(),
        tokio::runtime::Handle::current(),
        log_tx.clone(),
    ));
    batch_rename_watcher.start();
    let pdf_ocr_service = PdfOcrService::new(Some(log_tx.clone())).with_lang("chi_sim+eng");
    let server_handle = webhook::apply_webhook(
        config.server.port,
        webhook_client,
        file_manager,
        hotkey_manager,
        clipboard_snapshot_manager,
        batch_rename_watcher.clone(),
        pdf_ocr_service,
    )
    .await;

    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    server_handle.abort();
                    batch_rename_watcher.stop();
                    break;
                }
            }
        }
    }
    LOGIN_STATUS.store(false, Ordering::Relaxed);
    client.log("INFO", "服务已停止").await;
    Ok(())
}
