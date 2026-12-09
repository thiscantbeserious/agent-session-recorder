//! `cargo xtask ab-check`: no regression against another revision (ADR 11).
//!
//! Builds `agr` and the terminal dump of `ab_term_dump.rs` for two revisions in temp git
//! worktrees, runs both on a fixed sample of real recordings and compares every output byte
//! for byte. Recordings are only read, their hashes are checked before and after.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

const DUMP_SOURCE: &str = include_str!("ab_term_dump.rs");

/// A revision built in its own worktree and target dir.
struct Build {
    label: &'static str,
    agr: PathBuf,
    dump: PathBuf,
}

/// Removes the worktrees and the temp dir, also when the check fails half way.
struct Cleanup {
    root: PathBuf,
    tmp: PathBuf,
    worktrees: Vec<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for wt in &self.worktrees {
            let _ = Command::new("git")
                .current_dir(&self.root)
                .args(["worktree", "remove", "--force"])
                .arg(wt)
                .output();
        }
        let _ = Command::new("git")
            .current_dir(&self.root)
            .args(["worktree", "prune"])
            .output();
        let _ = fs::remove_dir_all(&self.tmp);
    }
}

fn run(cmd: &mut Command) -> Result<()> {
    let out = cmd
        .output()
        .with_context(|| format!("cannot start {cmd:?}"))?;
    if !out.status.success() {
        bail!("{cmd:?} failed:\n{}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}

fn git_root() -> Result<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()?;
    Ok(PathBuf::from(String::from_utf8(out.stdout)?.trim()))
}

fn hash_file(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn read_sample(sample: &Path) -> Result<Vec<PathBuf>> {
    let text =
        fs::read_to_string(sample).with_context(|| format!("cannot read {}", sample.display()))?;
    let files: Vec<PathBuf> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from)
        .collect();
    if let Some(missing) = files.iter().find(|f| !f.is_file()) {
        bail!("sample recording not found: {}", missing.display());
    }
    Ok(files)
}

fn build(
    root: &Path,
    tmp: &Path,
    label: &'static str,
    rev: &str,
    cleanup: &mut Cleanup,
) -> Result<Build> {
    let worktree = tmp.join(format!("wt-{label}"));
    run(Command::new("git")
        .current_dir(root)
        .args(["worktree", "add", "--detach"])
        .arg(&worktree)
        .arg(rev))?;
    cleanup.worktrees.push(worktree.clone());
    fs::create_dir_all(worktree.join("examples"))?;
    fs::write(worktree.join("examples/ab_term_dump.rs"), DUMP_SOURCE)?;
    let target = root.join("target/ab-check").join(format!("target-{label}"));
    println!("building {label} ({rev}) ...");
    run(Command::new("cargo")
        .current_dir(&worktree)
        .env("CARGO_TARGET_DIR", &target)
        .args([
            "build",
            "--release",
            "--bin",
            "agr",
            "--example",
            "ab_term_dump",
        ]))?;
    Ok(Build {
        label,
        agr: target.join("release/agr"),
        dump: target.join("release/examples/ab_term_dump"),
    })
}

/// `agr analyze --debug --output=cleaned.txt` with a fresh temp HOME and cwd, same paths for both builds.
fn analyze(b: &Build, tmp: &Path, recording: &Path, result: &Path) -> Result<()> {
    let (home, cwd) = (tmp.join("home"), tmp.join("cwd"));
    for dir in [&home, &cwd] {
        let _ = fs::remove_dir_all(dir);
        fs::create_dir_all(dir)?;
    }
    let out = Command::new(&b.agr)
        .current_dir(&cwd)
        .env("HOME", &home)
        .args(["analyze"])
        .arg(recording)
        .args(["--debug", "--output=cleaned.txt"])
        .output()?;
    let mut blob = format!("exit: {:?}\n--stdout--\n", out.status.code()).into_bytes();
    blob.extend(&out.stdout);
    blob.extend(b"--stderr--\n");
    blob.extend(&out.stderr);
    blob.extend(b"--file--\n");
    blob.extend(fs::read(cwd.join("cleaned.txt")).unwrap_or_default());
    fs::write(result, blob)?;
    Ok(())
}

fn dump(b: &Build, recording: &Path, result: &Path) -> Result<()> {
    let status = Command::new(&b.dump)
        .arg(recording)
        .stdout(Stdio::from(File::create(result)?))
        .status()?;
    if !status.success() {
        bail!("{} dump failed on {}", b.label, recording.display());
    }
    Ok(())
}

/// First differing line as `line N`, `None` when both files are identical.
fn first_diff(a: &Path, b: &Path) -> Result<Option<String>> {
    let (mut ra, mut rb) = (
        BufReader::new(File::open(a)?),
        BufReader::new(File::open(b)?),
    );
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    for n in 1.. {
        la.clear();
        lb.clear();
        let (ea, eb) = (
            ra.read_until(b'\n', &mut la)?,
            rb.read_until(b'\n', &mut lb)?,
        );
        if la != lb {
            return Ok(Some(format!("line {n}")));
        }
        if ea == 0 && eb == 0 {
            break;
        }
    }
    Ok(None)
}

fn hashes(files: &[PathBuf]) -> Result<Vec<String>> {
    files.iter().map(|f| hash_file(f)).collect()
}

/// What differs for recording `i`, empty when both revisions gave the same bytes.
fn differences(tmp: &Path, i: usize) -> Vec<String> {
    ["analyze", "dump"]
        .iter()
        .filter_map(|kind| {
            let name = format!("{i}.{kind}");
            match first_diff(
                &tmp.join("res-base").join(&name),
                &tmp.join("res-head").join(&name),
            ) {
                Ok(None) => None,
                Ok(Some(at)) => Some(format!("{kind} differs at {at}")),
                Err(e) => Some(format!("{kind} not comparable: {e}")),
            }
        })
        .collect()
}

fn run_both(builds: &[Build], tmp: &Path, i: usize, rec: &Path) -> Result<()> {
    for b in builds {
        let dir = tmp.join(format!("res-{}", b.label));
        fs::create_dir_all(&dir)?;
        analyze(b, tmp, rec, &dir.join(format!("{i}.analyze")))?;
        dump(b, rec, &dir.join(format!("{i}.dump")))?;
    }
    Ok(())
}

/// Returns `true` when every recording is byte-identical on both revisions.
pub fn ab_check(base: &str, head: &str, sample: &Path) -> Result<bool> {
    let root = git_root()?;
    let files = read_sample(&root.join(sample))?;
    let before = hashes(&files)?;
    let tmp = std::env::temp_dir().join(format!("agr-ab-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    let mut cleanup = Cleanup {
        root: root.clone(),
        tmp: tmp.clone(),
        worktrees: Vec::new(),
    };
    let builds = [
        build(&root, &tmp, "base", base, &mut cleanup)?,
        build(&root, &tmp, "head", head, &mut cleanup)?,
    ];
    let mut differing = 0;
    for (i, rec) in files.iter().enumerate() {
        run_both(&builds, &tmp, i, rec)?;
        let found = differences(&tmp, i);
        differing += usize::from(!found.is_empty());
        let shown = if found.is_empty() {
            "same".to_string()
        } else {
            found.join(", ")
        };
        println!("{shown}  {}", rec.display());
    }
    if hashes(&files)? != before {
        bail!("a recording changed during the check, the sample is read-only");
    }
    println!(
        "recordings unchanged, {} compared, {differing} differ",
        files.len()
    );
    Ok(differing == 0)
}
