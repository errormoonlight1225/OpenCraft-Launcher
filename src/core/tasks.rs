//! Background tasks with progress, shown in the UI's task list.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub struct Task {
    pub id: u64,
    pub title: String,
    inner: Mutex<TaskState>,
    cancel: AtomicBool,
}

#[derive(Clone, Default)]
pub struct TaskState {
    pub stage: String,
    pub detail: String,
    /// None = indeterminate
    pub progress: Option<f32>,
    pub done: bool,
    pub error: Option<String>,
    pub finished_at: u64,
}

impl Task {
    pub fn stage(&self, s: &str) {
        let mut i = self.inner.lock().unwrap();
        i.stage = s.to_string();
        i.detail.clear();
        i.progress = None;
    }
    pub fn detail(&self, s: impl Into<String>) {
        self.inner.lock().unwrap().detail = s.into();
    }
    pub fn progress(&self, p: Option<f32>) {
        self.inner.lock().unwrap().progress = p;
    }
    pub fn set(&self, done: usize, total: usize) {
        let mut i = self.inner.lock().unwrap();
        i.progress = Some(if total == 0 { 1.0 } else { done as f32 / total as f32 });
        i.detail = format!("{done} / {total}");
    }
    pub fn state(&self) -> TaskState {
        self.inner.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    pub fn check(&self) -> anyhow_lite::Result<()> {
        if self.cancelled() {
            Err("已取消".into())
        } else {
            Ok(())
        }
    }
}

static TASKS: OnceLock<Mutex<Vec<Arc<Task>>>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(1);

fn list_cell() -> &'static Mutex<Vec<Arc<Task>>> {
    TASKS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn list() -> Vec<Arc<Task>> {
    let mut l = list_cell().lock().unwrap();
    let now = super::platform::now_ms();
    // Forget finished tasks after a while.
    l.retain(|t| {
        let s = t.state();
        !(s.done && s.error.is_none() && now.saturating_sub(s.finished_at) > 6000)
            && !(s.done && now.saturating_sub(s.finished_at) > 60000)
    });
    l.clone()
}

pub fn dismiss(id: u64) {
    list_cell().lock().unwrap().retain(|t| t.id != id);
}

pub fn running() -> usize {
    list().iter().filter(|t| !t.state().done).count()
}

/// Spawn `f` on a worker thread as a tracked task.
pub fn spawn<F>(title: impl Into<String>, f: F) -> Arc<Task>
where
    F: FnOnce(&Task) -> anyhow_lite::Result<()> + Send + 'static,
{
    let task = Arc::new(Task {
        id: SEQ.fetch_add(1, Ordering::SeqCst),
        title: title.into(),
        inner: Mutex::new(TaskState::default()),
        cancel: AtomicBool::new(false),
    });
    list_cell().lock().unwrap().push(task.clone());
    let t = task.clone();
    std::thread::spawn(move || {
        let r = f(&t);
        let mut i = t.inner.lock().unwrap();
        i.done = true;
        i.finished_at = super::platform::now_ms();
        i.progress = Some(1.0);
        if let Err(e) = r {
            log::error!("task '{}' failed: {}", t.title, e);
            i.error = Some(e.to_string());
        }
        drop(i);
        super::request_repaint();
    });
    task
}

/// Minimal string-based error type used throughout the core.
pub mod anyhow_lite {
    use std::fmt;
    #[derive(Debug, Clone)]
    pub struct Error(pub String);
    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl std::error::Error for Error {}
    impl From<String> for Error {
        fn from(s: String) -> Self {
            Error(s)
        }
    }
    impl From<&str> for Error {
        fn from(s: &str) -> Self {
            Error(s.to_string())
        }
    }
    macro_rules! from_err {
        ($($t:ty),*) => {$(impl From<$t> for Error { fn from(e: $t) -> Self { Error(e.to_string()) } })*};
    }
    from_err!(std::io::Error, serde_json::Error, ureq::Error, zip::result::ZipError, mlua::Error, std::num::ParseIntError, regex::Error);
    pub type Result<T> = std::result::Result<T, Error>;

    #[macro_export]
    macro_rules! bail {
        ($($arg:tt)*) => { return Err($crate::core::Error(format!($($arg)*))) };
    }
}
