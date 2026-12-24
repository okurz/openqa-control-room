use std::process::Command;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::prelude::*;

use crate::state::UiState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskResult {
    Status(String),
}

pub fn poll_tasks(tasks: Res<TaskQueue>, mut state: ResMut<UiState>) {
    while let Some(result) = tasks.try_recv() {
        match result {
            TaskResult::Status(message) => {
                state.status = message;
                state.dirty = true;
            }
        }
    }
}

#[derive(Resource)]
pub struct TaskQueue {
    sender: Sender<TaskResult>,
    receiver: Mutex<Receiver<TaskResult>>,
}

impl Default for TaskQueue {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver: Mutex::new(receiver),
        }
    }
}

impl TaskQueue {
    pub fn send(&self, result: TaskResult) {
        let _ = self.sender.send(result);
    }

    pub fn try_recv(&self) -> Option<TaskResult> {
        self.receiver.lock().ok()?.try_recv().ok()
    }

    pub fn open_url(&self, url: String) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = Command::new("xdg-open")
                .arg(&url)
                .spawn()
                .map(|_| format!("Opened {url}"))
                .unwrap_or_else(|error| format!("Could not open browser: {error}"));
            let _ = sender.send(TaskResult::Status(result));
        });
    }
}
