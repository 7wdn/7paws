//! Non-Windows stub: the Phase 0 spike only ships global hooks on Windows.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};

use crate::InputSample;

pub fn start(_privacy: Arc<AtomicBool>) -> Result<Receiver<InputSample>, String> {
    let (_tx, rx) = mpsc::channel();
    Ok(rx)
}
