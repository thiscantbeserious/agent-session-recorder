//! A tmux session on a private socket, so the user's own tmux sessions are never touched.

use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const TMUX: &str = "/opt/homebrew/bin/tmux";

pub struct Pane {
    socket: String,
    name: String,
}

impl Pane {
    /// Start `command` in a detached 120x40 pane with the given extra environment.
    pub fn start(
        socket: &str,
        name: &str,
        cwd: &str,
        env: &[(&str, String)],
        command: &str,
    ) -> Result<Self, String> {
        let pane = Pane {
            socket: socket.to_string(),
            name: name.to_string(),
        };
        let mut cmd = Command::new(TMUX);
        cmd.args([
            "-L",
            socket,
            "new-session",
            "-d",
            "-s",
            name,
            "-x",
            "120",
            "-y",
            "40",
            "-c",
            cwd,
        ]);
        for (key, value) in env {
            cmd.arg("-e").arg(format!("{key}={value}"));
        }
        cmd.arg(command);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).to_string());
        }
        Ok(pane)
    }

    fn tmux(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new(TMUX)
            .args(["-L", &self.socket])
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    pub fn alive(&self) -> bool {
        Command::new(TMUX)
            .args(["-L", &self.socket, "has-session", "-t", &self.name])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    pub fn screen(&self) -> String {
        self.tmux(&["capture-pane", "-p", "-t", &self.name])
            .unwrap_or_default()
    }

    /// Type `text` and press Enter.
    pub fn type_line(&self, text: &str) -> Result<(), String> {
        self.tmux(&["send-keys", "-t", &self.name, "-l", text])?;
        sleep(Duration::from_millis(400));
        self.key("Enter")
    }

    pub fn key(&self, key: &str) -> Result<(), String> {
        self.tmux(&["send-keys", "-t", &self.name, key]).map(|_| ())
    }

    /// Wait until `done` holds for the screen, `Err` after `secs`.
    pub fn wait_screen(
        &self,
        secs: u64,
        what: &str,
        done: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if done(&self.screen()) {
                return Ok(());
            }
            sleep(Duration::from_millis(500));
        }
        Err(format!("timeout waiting for {what}"))
    }

    pub fn kill(&self) {
        let _ = self.tmux(&["kill-server"]);
    }
}
