//! Event hooks that plugins subscribe to ("launch:before", "game:exit", ...).

use serde_json::Value;
use std::sync::{Mutex, OnceLock};

type Handler = Box<dyn Fn(&str, &mut Value) + Send + Sync>;
static HANDLERS: OnceLock<Mutex<Vec<Handler>>> = OnceLock::new();

pub fn register(h: impl Fn(&str, &mut Value) + Send + Sync + 'static) {
    HANDLERS.get_or_init(|| Mutex::new(vec![])).lock().unwrap().push(Box::new(h));
}

/// Call every handler; they may modify `ctx` in place.
pub fn emit(event: &str, ctx: &mut Value) {
    if let Some(h) = HANDLERS.get() {
        for f in h.lock().unwrap().iter() {
            f(event, ctx);
        }
    }
}
