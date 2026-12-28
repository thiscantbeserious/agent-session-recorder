//! xtask - Build tasks for AGR
//!
//! Run with: cargo xtask <command>
//!
//! Commands:
//! - gen-docs: Generate documentation (man pages, COMMANDS.md, wiki)
//! - update-wiki: Clone/update wiki repo, generate docs, and optionally push
//! - validate-workflow: Validate role/workflow documentation invariants
//! - validate-plan: Validate PLAN.md for deterministic parallel execution
//! - coordinate-plan: Print dependency-safe coordinator schedule for parallel stages

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand};

use agr::cli::Cli;

mod ab_check;
mod live_check;
mod workflow;

#[derive(Parser)]
#[command(name = "xtask")]
#[command(about = "Build tasks for AGR")]
struct Xtask {
    #[command(subcommand)]
    command: XtaskCommand,
}

#[derive(Subcommand)]
enum XtaskCommand {
    /// Generate documentation from CLI definitions
    #[command(name = "gen-docs")]
    GenDocs {
        /// Output directory (default: docs/)
        #[arg(long, short, default_value = "docs")]
        output: PathBuf,

        /// Generate man pages
        #[arg(long)]
        man: bool,

        /// Generate COMMANDS.md
        #[arg(long)]
        markdown: bool,

        /// Generate wiki pages
        #[arg(long)]
        wiki: bool,

        /// Generate all formats (default if no specific format is specified)
        #[arg(long)]
        all: bool,
    },

    /// Update the GitHub wiki with generated documentation
    #[command(name = "update-wiki")]
    UpdateWiki {
        /// Wiki repository URL (default: inferred from origin)
        #[arg(long)]
        repo: Option<String>,

        /// Directory to clone wiki into (default: .wiki)
        #[arg(long, default_value = ".wiki")]
        wiki_dir: PathBuf,

        /// Commit message for wiki update
        #[arg(long, short, default_value = "docs: update wiki from gen-docs")]
        message: String,

        /// Push changes after committing
        #[arg(long)]
        push: bool,

        /// Only generate and copy, don't commit
        #[arg(long)]
        no_commit: bool,
    },

    /// Validate role/workflow documentation invariants
    #[command(name = "validate-workflow")]
    ValidateWorkflow,

    /// Validate PLAN.md structure for deterministic parallel execution
    #[command(name = "validate-plan")]
    ValidatePlan {
        /// Path to PLAN.md
        #[arg(long)]
        plan: PathBuf,
    },

    /// A/B no-regression check of two revisions on a fixed sample of recordings
    #[command(name = "ab-check")]
    AbCheck {
        /// Revision that holds the known good behaviour
        #[arg(long, default_value = "main")]
        base: String,

        /// Revision under test (committed state only)
        #[arg(long, default_value = "HEAD")]
        head: String,

        /// File with one recording path per line
        #[arg(long, default_value = ".state/feature-agr-transcript/ab-sample.txt")]
        sample: PathBuf,
    },

    /// Record scripted Claude Code sessions in tmux and check them with --check (one pass)
    #[command(name = "live-check")]
    LiveCheck {
        /// Only this session, as <case>-<renderer>, for example qa-inline
        #[arg(long)]
        only: Option<String>,

        /// Keep the scratch dir even when the pass is clean
        #[arg(long)]
        keep: bool,
    },

    /// Print coordinator spawn schedule for parallel implementers + independent review loops
    #[command(name = "coordinate-plan")]
    CoordinatePlan {
        /// Path to PLAN.md
        #[arg(long)]
        plan: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Xtask::parse();

    match args.command {
        XtaskCommand::GenDocs {
            output,
            man,
            markdown,
            wiki,
            all,
        } => {
            // If no specific format is specified, generate all
            let gen_all = all || (!man && !markdown && !wiki);

            if gen_all || man {
                generate_man_pages(&output)?;
            }
            if gen_all || markdown {
                generate_markdown(&output)?;
            }
            if gen_all || wiki {
                generate_wiki(&output)?;
            }
        }
        XtaskCommand::UpdateWiki {
            repo,
            wiki_dir,
            message,
            push,
            no_commit,
        } => {
            update_wiki(repo, &wiki_dir, &message, push, no_commit)?;
        }
        XtaskCommand::ValidateWorkflow => {
            workflow::validate::run()?;
        }
        XtaskCommand::ValidatePlan { plan } => {
            workflow::plan::validate_plan(&plan)?;
        }
        XtaskCommand::AbCheck { base, head, sample } => {
            if !ab_check::ab_check(&base, &head, &sample)? {
                std::process::exit(1);
            }
        }
        XtaskCommand::LiveCheck { only, keep } => {
            let agr = live_check::build_agr()?;
            let clean = live_check::run(live_check::LiveArgs { only, keep }, &agr)
                .map_err(anyhow::Error::msg)?;
            if !clean {
                std::process::exit(1);
            }
        }
        XtaskCommand::CoordinatePlan { plan } => {
            workflow::plan::coordinate_plan(&plan)?;
        }
    }

    Ok(())
}
/// Generate man pages using clap_mangen
fn generate_man_pages(output: &Path) -> Result<()> {
    use clap_mangen::Man;

    let man_dir = output.join("man");
    fs::create_dir_all(&man_dir).context("Failed to create man directory")?;

    let cmd = Cli::command();

    // Generate main man page
    let man = Man::new(cmd.clone());
    let mut buffer = Vec::new();
    man.render(&mut buffer)?;
    fs::write(man_dir.join("agr.1"), buffer)?;
    println!("Generated: {}/agr.1", man_dir.display());

    // Generate man pages for subcommands
    for subcommand in cmd.get_subcommands() {
        if subcommand.is_hide_set() {
            continue;
        }

        let name = subcommand.get_name();
        let man = Man::new(subcommand.clone());
        let mut buffer = Vec::new();
        man.render(&mut buffer)?;
        fs::write(man_dir.join(format!("agr-{}.1", name)), buffer)?;
        println!("Generated: {}/agr-{}.1", man_dir.display(), name);

        // Generate man pages for nested subcommands
        for nested in subcommand.get_subcommands() {
            if nested.is_hide_set() {
                continue;
            }
            let nested_name = nested.get_name();
            let man = Man::new(nested.clone());
            let mut buffer = Vec::new();
            man.render(&mut buffer)?;
            fs::write(
                man_dir.join(format!("agr-{}-{}.1", name, nested_name)),
                buffer,
            )?;
            println!(
                "Generated: {}/agr-{}-{}.1",
                man_dir.display(),
                name,
                nested_name
            );
        }
    }

    println!("Man pages generated in {}", man_dir.display());
    Ok(())
}

/// Arguments of a command as documented, hidden ones are left out.
fn visible_args(cmd: &clap::Command) -> Vec<&clap::Arg> {
    cmd.get_arguments().filter(|a| !a.is_hide_set()).collect()
}

/// Generate COMMANDS.md markdown documentation
fn generate_markdown(output: &Path) -> Result<()> {
    fs::create_dir_all(output).context("Failed to create output directory")?;

    let cmd = Cli::command();
    let mut markdown = String::new();

    // Header
    markdown.push_str("# AGR Command Reference\n\n");
    markdown.push_str("This document is auto-generated from the CLI definitions.\n\n");
    markdown.push_str("## Table of Contents\n\n");

    // Build TOC
    for subcommand in cmd.get_subcommands() {
        if subcommand.is_hide_set() {
            continue;
        }
        let name = subcommand.get_name();
        markdown.push_str(&format!("- [{}](#agr-{})\n", name, name));
    }
    markdown.push_str("\n---\n\n");

    // Main command
    markdown.push_str("## agr\n\n");
    if let Some(about) = cmd.get_about() {
        markdown.push_str(&format!("{}\n\n", about));
    }
    if let Some(long_about) = cmd.get_long_about() {
        markdown.push_str("```\n");
        markdown.push_str(&format!("{}\n", long_about));
        markdown.push_str("```\n\n");
    }

    // Subcommands
    for subcommand in cmd.get_subcommands() {
        if subcommand.is_hide_set() {
            continue;
        }

        let name = subcommand.get_name();
        markdown.push_str(&format!("## agr {}\n\n", name));

        if let Some(about) = subcommand.get_about() {
            markdown.push_str(&format!("{}\n\n", about));
        }

        // Arguments
        let args: Vec<_> = visible_args(subcommand);
        if !args.is_empty() {
            let positional: Vec<_> = args.iter().filter(|a| a.is_positional()).collect();
            let options: Vec<_> = args.iter().filter(|a| !a.is_positional()).collect();

            if !positional.is_empty() {
                markdown.push_str("### Arguments\n\n");
                for arg in positional {
                    let arg_name = arg.get_id().as_str();
                    if arg_name == "help" || arg_name == "version" {
                        continue;
                    }
                    markdown.push_str(&format!("- `<{}>`: ", arg_name.to_uppercase()));
                    if let Some(help) = arg.get_help() {
                        markdown.push_str(&format!("{}", help));
                    }
                    markdown.push('\n');
                }
                markdown.push('\n');
            }

            if !options.is_empty() {
                let non_help: Vec<_> = options
                    .iter()
                    .filter(|a| {
                        let id = a.get_id().as_str();
                        id != "help" && id != "version"
                    })
                    .collect();

                if !non_help.is_empty() {
                    markdown.push_str("### Options\n\n");
                    for arg in non_help {
                        let long = arg.get_long().map(|l| format!("--{}", l));
                        let short = arg.get_short().map(|s| format!("-{}", s));
                        let flag = match (long, short) {
                            (Some(l), Some(s)) => format!("{}, {}", s, l),
                            (Some(l), None) => l,
                            (None, Some(s)) => s,
                            _ => continue,
                        };
                        markdown.push_str(&format!("- `{}`: ", flag));
                        if let Some(help) = arg.get_help() {
                            markdown.push_str(&format!("{}", help));
                        }
                        markdown.push('\n');
                    }
                    markdown.push('\n');
                }
            }
        }

        // Long description
        if let Some(long_about) = subcommand.get_long_about() {
            markdown.push_str("### Description\n\n");
            markdown.push_str("```\n");
            markdown.push_str(&format!("{}\n", long_about));
            markdown.push_str("```\n\n");
        }

        // Nested subcommands
        let nested: Vec<_> = subcommand.get_subcommands().collect();
        if !nested.is_empty() {
            markdown.push_str("### Subcommands\n\n");
            for nested_cmd in nested {
                if nested_cmd.is_hide_set() {
                    continue;
                }
                let nested_name = nested_cmd.get_name();
                markdown.push_str(&format!("#### agr {} {}\n\n", name, nested_name));

                if let Some(about) = nested_cmd.get_about() {
                    markdown.push_str(&format!("{}\n\n", about));
                }

                // Nested arguments
                let nested_args: Vec<_> = visible_args(nested_cmd);
                let nested_positional: Vec<_> =
                    nested_args.iter().filter(|a| a.is_positional()).collect();
                let nested_options: Vec<_> =
                    nested_args.iter().filter(|a| !a.is_positional()).collect();

                if !nested_positional.is_empty() {
                    for arg in nested_positional {
                        let arg_name = arg.get_id().as_str();
                        if arg_name == "help" || arg_name == "version" {
                            continue;
                        }
                        markdown.push_str(&format!("- `<{}>`: ", arg_name.to_uppercase()));
                        if let Some(help) = arg.get_help() {
                            markdown.push_str(&format!("{}", help));
                        }
                        markdown.push('\n');
                    }
                    markdown.push('\n');
                }

                if !nested_options.is_empty() {
                    let non_help: Vec<_> = nested_options
                        .iter()
                        .filter(|a| {
                            let id = a.get_id().as_str();
                            id != "help" && id != "version"
                        })
                        .collect();

                    if !non_help.is_empty() {
                        for arg in non_help {
                            let long = arg.get_long().map(|l| format!("--{}", l));
                            let short = arg.get_short().map(|s| format!("-{}", s));
                            let flag = match (long, short) {
                                (Some(l), Some(s)) => format!("{}, {}", s, l),
                                (Some(l), None) => l,
                                (None, Some(s)) => s,
                                _ => continue,
                            };
                            markdown.push_str(&format!("- `{}`: ", flag));
                            if let Some(help) = arg.get_help() {
                                markdown.push_str(&format!("{}", help));
                            }
                            markdown.push('\n');
                        }
                        markdown.push('\n');
                    }
                }

                if let Some(long_about) = nested_cmd.get_long_about() {
                    markdown.push_str("```\n");
                    markdown.push_str(&format!("{}\n", long_about));
                    markdown.push_str("```\n\n");
                }
            }
        }

        markdown.push_str("---\n\n");
    }

    // Footer
    markdown.push_str("\n*Generated by `cargo xtask gen-docs`*\n");

    let output_path = output.join("COMMANDS.md");
    fs::write(&output_path, markdown)?;
    println!("Generated: {}", output_path.display());

    Ok(())
}

/// The hand-written intro of a command page, `None` only when the file does not exist.
/// It lives in the repo, not in the output dir, so `-o other` still finds it.
fn wiki_intro(name: &str) -> Result<Option<String>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/wiki-intro")
        .join(format!("{name}.md"));
    match fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed to read {}", path.display())),
    }
}

/// Generate GitHub Wiki pages
fn generate_wiki(output: &Path) -> Result<()> {
    let wiki_dir = output.join("wiki");
    fs::create_dir_all(&wiki_dir).context("Failed to create wiki directory")?;

    let cmd = Cli::command();

    // Home page
    let mut home = String::new();
    home.push_str("# AGR Wiki\n\n");
    home.push_str("Welcome to the AGR (Agent Session Recorder) wiki.\n\n");
    home.push_str("## [[Configuration]]\n\n");
    home.push_str("## Commands\n\n");

    for subcommand in cmd.get_subcommands() {
        if subcommand.is_hide_set() {
            continue;
        }
        let name = subcommand.get_name();
        if let Some(about) = subcommand.get_about() {
            home.push_str(&format!("- [[{}|Command-{}]] - {}\n", name, name, about));
        } else {
            home.push_str(&format!("- [[{}|Command-{}]]\n", name, name));
        }
    }

    fs::write(wiki_dir.join("Home.md"), home)?;
    println!("Generated: {}/Home.md", wiki_dir.display());

    // Configuration page (auto-generated from config::docs)
    let config_md = agr::config::docs::generate_config_markdown();
    fs::write(wiki_dir.join("Configuration.md"), config_md)?;
    println!("Generated: {}/Configuration.md", wiki_dir.display());

    // Individual command pages
    for subcommand in cmd.get_subcommands() {
        if subcommand.is_hide_set() {
            continue;
        }

        let name = subcommand.get_name();
        let mut page = String::new();

        page.push_str(&format!("# agr {}\n\n", name));

        if let Some(about) = subcommand.get_about() {
            page.push_str(&format!("{}\n\n", about));
        }

        // A hand-written intro in docs/wiki-intro/<name>.md survives regeneration.
        if let Some(intro) = wiki_intro(name)? {
            page.push_str(intro.trim_end());
            page.push_str("\n\n");
        }

        page.push_str("## Usage\n\n");
        page.push_str(&format!("```\nagr {} [OPTIONS]", name));

        // Add positional args to usage
        for arg in visible_args(subcommand) {
            if arg.is_positional() {
                let arg_name = arg.get_id().as_str();
                if arg_name != "help" && arg_name != "version" {
                    if arg.is_required_set() {
                        page.push_str(&format!(" <{}>", arg_name.to_uppercase()));
                    } else {
                        page.push_str(&format!(" [{}]", arg_name.to_uppercase()));
                    }
                }
            }
        }
        page.push_str("\n```\n\n");

        // Arguments
        let args: Vec<_> = visible_args(subcommand);
        let positional: Vec<_> = args.iter().filter(|a| a.is_positional()).collect();
        let options: Vec<_> = args.iter().filter(|a| !a.is_positional()).collect();

        if !positional.is_empty() {
            page.push_str("## Arguments\n\n");
            page.push_str("| Argument | Description |\n");
            page.push_str("|----------|-------------|\n");
            for arg in positional {
                let arg_name = arg.get_id().as_str();
                if arg_name == "help" || arg_name == "version" {
                    continue;
                }
                let help = arg.get_help().map(|h| h.to_string()).unwrap_or_default();
                page.push_str(&format!("| `{}` | {} |\n", arg_name.to_uppercase(), help));
            }
            page.push('\n');
        }

        let non_help_options: Vec<_> = options
            .iter()
            .filter(|a| {
                let id = a.get_id().as_str();
                id != "help" && id != "version"
            })
            .collect();

        if !non_help_options.is_empty() {
            page.push_str("## Options\n\n");
            page.push_str("| Option | Description |\n");
            page.push_str("|--------|-------------|\n");
            for arg in non_help_options {
                let long = arg.get_long().map(|l| format!("--{}", l));
                let short = arg.get_short().map(|s| format!("-{}", s));
                let flag = match (long, short) {
                    (Some(l), Some(s)) => format!("{}, {}", s, l),
                    (Some(l), None) => l,
                    (None, Some(s)) => s,
                    _ => continue,
                };
                let help = arg.get_help().map(|h| h.to_string()).unwrap_or_default();
                page.push_str(&format!("| `{}` | {} |\n", flag, help));
            }
            page.push('\n');
        }

        // Description
        if let Some(long_about) = subcommand.get_long_about() {
            page.push_str("## Description\n\n");
            page.push_str(&format!("{}\n\n", long_about));
        }

        // Subcommands
        let nested: Vec<_> = subcommand.get_subcommands().collect();
        if !nested.is_empty() {
            page.push_str("## Subcommands\n\n");
            for nested_cmd in nested {
                if nested_cmd.is_hide_set() {
                    continue;
                }
                let nested_name = nested_cmd.get_name();
                page.push_str(&format!("### {} {}\n\n", name, nested_name));

                if let Some(about) = nested_cmd.get_about() {
                    page.push_str(&format!("{}\n\n", about));
                }

                if let Some(long_about) = nested_cmd.get_long_about() {
                    page.push_str(&format!("{}\n\n", long_about));
                }
            }
        }

        let filename = format!("Command-{}.md", name);
        fs::write(wiki_dir.join(&filename), page)?;
        println!("Generated: {}/{}", wiki_dir.display(), filename);
    }

    println!("Wiki pages generated in {}", wiki_dir.display());
    Ok(())
}

/// Update the GitHub wiki repository
fn update_wiki(
    repo: Option<String>,
    wiki_dir: &Path,
    message: &str,
    push: bool,
    no_commit: bool,
) -> Result<()> {
    use std::process::Command;

    // Determine wiki repo URL
    let wiki_repo = if let Some(url) = repo {
        url
    } else {
        // Try to infer from git remote
        let output = Command::new("git")
            .args(["remote", "get-url", "origin"])
            .output()
            .context("Failed to get git remote URL")?;

        if !output.status.success() {
            anyhow::bail!("Failed to get origin remote URL. Please specify --repo manually.");
        }

        let origin_url = String::from_utf8_lossy(&output.stdout).trim().to_string();

        // Convert to wiki URL (SSH or HTTPS)
        if origin_url.contains("git@github.com:") {
            // SSH format: git@github.com:user/repo.git -> git@github.com:user/repo.wiki.git
            origin_url.replace(".git", ".wiki.git")
        } else if origin_url.contains("github.com") {
            // HTTPS format: https://github.com/user/repo.git -> https://github.com/user/repo.wiki.git
            origin_url.replace(".git", ".wiki.git")
        } else {
            anyhow::bail!(
                "Could not infer wiki URL from origin: {}. Please specify --repo manually.",
                origin_url
            );
        }
    };

    println!("Wiki repository: {}", wiki_repo);

    // Clone or update wiki repo
    if wiki_dir.exists() {
        println!("Updating existing wiki clone at {}", wiki_dir.display());
        let status = Command::new("git")
            .args(["-C", &wiki_dir.to_string_lossy(), "pull", "--rebase"])
            .status()
            .context("Failed to pull wiki updates")?;

        if !status.success() {
            anyhow::bail!("Failed to update wiki repository");
        }
    } else {
        println!("Cloning wiki to {}", wiki_dir.display());
        let status = Command::new("git")
            .args(["clone", &wiki_repo, &wiki_dir.to_string_lossy()])
            .status()
            .context("Failed to clone wiki repository")?;

        if !status.success() {
            anyhow::bail!("Failed to clone wiki repository. Make sure the wiki exists on GitHub.");
        }
    }

    // Generate wiki pages to temp location
    let temp_wiki = PathBuf::from("docs");
    generate_wiki(&temp_wiki)?;

    // Copy generated files to wiki directory
    let source_dir = temp_wiki.join("wiki");
    println!(
        "Copying generated pages from {} to {}",
        source_dir.display(),
        wiki_dir.display()
    );

    for entry in fs::read_dir(&source_dir).context("Failed to read generated wiki directory")? {
        let entry = entry?;
        let source_path = entry.path();
        if source_path.is_file() {
            let file_name = source_path.file_name().unwrap();
            let dest_path = wiki_dir.join(file_name);
            fs::copy(&source_path, &dest_path).with_context(|| {
                format!(
                    "Failed to copy {} to {}",
                    source_path.display(),
                    dest_path.display()
                )
            })?;
            println!("  Copied: {}", file_name.to_string_lossy());
        }
    }

    if no_commit {
        println!("\nWiki files updated (no commit due to --no-commit)");
        println!("Wiki directory: {}", wiki_dir.display());
        return Ok(());
    }

    // Stage all changes
    let status = Command::new("git")
        .args(["-C", &wiki_dir.to_string_lossy(), "add", "-A"])
        .status()
        .context("Failed to stage wiki changes")?;

    if !status.success() {
        anyhow::bail!("Failed to stage wiki changes");
    }

    // Check if there are changes to commit
    let output = Command::new("git")
        .args(["-C", &wiki_dir.to_string_lossy(), "status", "--porcelain"])
        .output()
        .context("Failed to check wiki status")?;

    if output.stdout.is_empty() {
        println!("\nNo changes to commit - wiki is up to date");
        return Ok(());
    }

    // Commit changes
    let status = Command::new("git")
        .args(["-C", &wiki_dir.to_string_lossy(), "commit", "-m", message])
        .status()
        .context("Failed to commit wiki changes")?;

    if !status.success() {
        anyhow::bail!("Failed to commit wiki changes");
    }

    println!("\nCommitted wiki changes: {}", message);

    if push {
        println!("Pushing to remote...");
        let status = Command::new("git")
            .args(["-C", &wiki_dir.to_string_lossy(), "push"])
            .status()
            .context("Failed to push wiki changes")?;

        if !status.success() {
            anyhow::bail!("Failed to push wiki changes");
        }
        println!("Wiki pushed successfully!");
    } else {
        println!("\nTo push the wiki changes, run:");
        println!("  cd {} && git push", wiki_dir.display());
        println!("Or use --push flag next time");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_args_skips_hidden_flags() {
        let cmd = clap::Command::new("x")
            .arg(clap::Arg::new("shown").long("shown"))
            .arg(clap::Arg::new("secret").long("secret").hide(true));
        let ids: Vec<_> = visible_args(&cmd)
            .iter()
            .map(|a| a.get_id().as_str())
            .collect();
        assert_eq!(ids, ["shown"]);
    }
}
