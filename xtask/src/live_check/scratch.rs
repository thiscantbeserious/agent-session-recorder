//! The scratch world of a live check: a HOME with an agr config, a recording dir, a `claude`
//! shim, the harness MCP server. Nothing here touches the user's settings or recordings.

use super::pure::{config_toml, mcp_config_json, shim_script};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const MCP_SERVER: &str = include_str!("mcp_server.py");

pub struct Scratch {
    pub root: PathBuf,
    pub home: PathBuf,
    pub rec: PathBuf,
    pub shim_dir: PathBuf,
    pub mcp_config: PathBuf,
    pub real_home: PathBuf,
    pub agr: PathBuf,
    pub socket: String,
}

/// The real `claude` binary, not the shell function that wraps it.
fn real_claude() -> Result<String, String> {
    let out = Command::new("/bin/sh")
        .args(["-c", "command -v claude"])
        .output()
        .map_err(|e| e.to_string())?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.starts_with('/') {
        Ok(path)
    } else {
        Err("claude is not on the PATH of a plain shell".to_string())
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

impl Scratch {
    pub fn create(agr: &Path) -> Result<Self, String> {
        let root = PathBuf::from(format!("/tmp/agr-live-{}", std::process::id()));
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let root = fs::canonicalize(&root).map_err(|e| e.to_string())?;
        let real_home = PathBuf::from(std::env::var("HOME").map_err(|_| "HOME is not set")?);
        let s = Scratch {
            home: root.join("home"),
            rec: root.join("rec"),
            shim_dir: root.join("shim"),
            mcp_config: root.join("mcp/mcp.json"),
            agr: agr.to_path_buf(),
            socket: format!("agrlive-{}", std::process::id()),
            real_home,
            root,
        };
        s.populate()?;
        Ok(s)
    }

    fn populate(&self) -> Result<(), String> {
        write(
            &self.home.join(".config/agr/config.toml"),
            &config_toml(&self.rec.to_string_lossy()),
        )?;
        fs::create_dir_all(&self.rec).map_err(|e| e.to_string())?;
        let shim = self.shim_dir.join("claude");
        write(
            &shim,
            &shim_script(&self.real_home.to_string_lossy(), &real_claude()?),
        )?;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        let server = self.root.join("mcp/server.py");
        write(&server, MCP_SERVER)?;
        write(
            &self.mcp_config,
            &mcp_config_json(&server.to_string_lossy()),
        )
    }

    /// A working dir under the scratch root with the 200 line file for the collapsed case.
    pub fn workdir(&self, name: &str) -> Result<PathBuf, String> {
        let dir = self.root.join("work").join(name);
        let text: String = (1..=200).map(|i| format!("line {i}\n")).collect();
        write(&dir.join("lines.txt"), &text)?;
        Ok(dir)
    }

    pub fn remove(&self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
