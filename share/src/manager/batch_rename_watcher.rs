use aircraft_types::logger::LogMessage;
use chrono::Local;
use notify::{Event, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::sync::Mutex as AsyncMutex;

/// 监听配置目录中的 PDF 变化，防抖后触发批量重命名。
pub struct BatchRenameWatcherManager {
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
    shutdown_tx: Mutex<Option<watch::Sender<bool>>>,
    enabled: Mutex<bool>,
    watch_dir: Mutex<String>,
    runtime: Handle,
    log_tx: Sender<LogMessage>,
    /// 串行化扫描任务，避免上一次重命名未结束时又扫描同一目录
    scan_lock: Arc<AsyncMutex<()>>,
}

impl BatchRenameWatcherManager {
    pub fn new(
        enabled: bool,
        watch_dir: String,
        runtime: Handle,
        log_tx: Sender<LogMessage>,
    ) -> Self {
        Self {
            handle: Mutex::new(None),
            shutdown_tx: Mutex::new(None),
            enabled: Mutex::new(enabled),
            watch_dir: Mutex::new(watch_dir),
            runtime,
            log_tx,
            scan_lock: Arc::new(AsyncMutex::new(())),
        }
    }

    pub fn start(&self) {
        let enabled = *self.enabled.lock().unwrap();
        let dir = self.watch_dir.lock().unwrap().clone();
        if !enabled || dir.trim().is_empty() {
            return;
        }
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        *self.shutdown_tx.lock().unwrap() = Some(shutdown_tx);
        let runtime = self.runtime.clone();
        let log_tx = self.log_tx.clone();
        let scan_lock = self.scan_lock.clone();
        *self.handle.lock().unwrap() = Some(std::thread::spawn(move || {
            watch_dir_loop(dir, shutdown_rx, runtime, log_tx, scan_lock);
        }));
    }

    pub fn stop(&self) {
        if let Some(tx) = self.shutdown_tx.lock().unwrap().take() {
            let _ = tx.send(true);
        }
        // 等待线程退出，确保旧 watcher 释放后再监听同一目录
        if let Some(handle) = self.handle.lock().unwrap().take() {
            let _ = handle.join();
        }
    }

    pub fn reload(&self) {
        self.stop();
        self.start();
    }

    /// 立即触发一次扫描（例如登录成功后），未启用或目录为空时忽略。
    pub fn scan_once(&self) {
        let enabled = *self.enabled.lock().unwrap();
        let dir = self.watch_dir.lock().unwrap().clone();
        if !enabled || dir.trim().is_empty() {
            return;
        }
        spawn_scan(
            dir,
            self.runtime.clone(),
            self.log_tx.clone(),
            self.scan_lock.clone(),
        );
    }

    /// 配置变化时调用：仅当开关或路径变化才重启监听器。
    pub fn update_config(&self, enabled: bool, watch_dir: String) {
        let changed = {
            let mut cur_enabled = self.enabled.lock().unwrap();
            let mut cur_dir = self.watch_dir.lock().unwrap();
            let changed = *cur_enabled != enabled || *cur_dir != watch_dir;
            *cur_enabled = enabled;
            *cur_dir = watch_dir.clone();
            changed
        };
        if !changed {
            return;
        }
        send_log(
            &self.log_tx,
            "INFO",
            &format!("[批量重命名] 配置已变更（启用: {enabled}，目录: {watch_dir}），重载监听器"),
        );
        self.reload();
        // 新目录里已有的 PDF 不会产生文件事件，重载后立即扫描一次
        if enabled && !watch_dir.trim().is_empty() {
            spawn_scan(
                watch_dir,
                self.runtime.clone(),
                self.log_tx.clone(),
                self.scan_lock.clone(),
            );
        }
    }
}

/// 在异步运行时中触发一次目录扫描，扫描任务串行执行。
fn spawn_scan(
    dir: String,
    runtime: Handle,
    log_tx: Sender<LogMessage>,
    scan_lock: Arc<AsyncMutex<()>>,
) {
    runtime.spawn(async move {
        let _guard = scan_lock.lock().await;
        if let Err(e) = crate::batch_rename::rename(&dir).await {
            send_log(&log_tx, "ERROR", &format!("[批量重命名] 重命名失败: {e}"));
        }
    });
}

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map_or(false, |ext| ext.eq_ignore_ascii_case("pdf"))
}

fn send_log(log_tx: &Sender<LogMessage>, level: &str, message: &str) {
    let _ = log_tx.send(LogMessage {
        time_stamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        level: level.to_string(),
        message: message.to_string(),
    });
}

fn watch_dir_loop(
    dir: String,
    shutdown_rx: watch::Receiver<bool>,
    runtime: Handle,
    log_tx: Sender<LogMessage>,
    scan_lock: Arc<AsyncMutex<()>>,
) {
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = match notify::recommended_watcher(tx) {
        Ok(watcher) => watcher,
        Err(e) => {
            send_log(
                &log_tx,
                "ERROR",
                &format!("[批量重命名] 创建文件监听器失败: {e}"),
            );
            return;
        }
    };
    if let Err(e) = watcher.watch(Path::new(&dir), RecursiveMode::Recursive) {
        send_log(
            &log_tx,
            "ERROR",
            &format!("[批量重命名] 监听目录失败 {dir}: {e}"),
        );
        return;
    }
    send_log(&log_tx, "INFO", &format!("[批量重命名] 开始监听目录: {dir}"));

    let debounce = Duration::from_secs(1);
    let mut pending_since: Option<Instant> = None;
    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(event)) => {
                if event.paths.iter().any(|path| is_pdf(path)) {
                    // 每次新事件都重置计时，目录静止 1 秒后才执行
                    pending_since = Some(Instant::now());
                }
            }
            Ok(Err(e)) => send_log(&log_tx, "ERROR", &format!("[批量重命名] 监听错误: {e}")),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if pending_since.map_or(false, |since| since.elapsed() >= debounce) {
            pending_since = None;
            spawn_scan(
                dir.clone(),
                runtime.clone(),
                log_tx.clone(),
                scan_lock.clone(),
            );
        }
    }
    send_log(&log_tx, "INFO", &format!("[批量重命名] 停止监听目录: {dir}"));
}
