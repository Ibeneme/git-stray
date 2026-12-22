use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

const HELP: &str = "\
git-stray: finds work that exists only on this computer.
Looks through every git repository in a folder. It never changes or uploads anything.

USAGE:
    git stray [OPTIONS] [FOLDER]

OPTIONS:
    -d, --depth <N>   How many folders deep to look [default: 6]
    -a, --all         Also list repositories with nothing at risk
    -p, --paths       Print only the paths of repositories with stray work
    -s, --skip <NAME> Skip folders with this name, and can be repeated
    -h, --help        Show this help
    -V, --version     Show the version

EXIT CODES:
    0  everything is saved elsewhere    1  stray work found    2  something went wrong
";

const SKIPPED: &[&str] = &["node_modules", "target", "vendor", "Library", "venv", "Pods"];

#[derive(Debug, Default, PartialEq, Eq)]
struct Stray {
    uncommitted: usize,
    unpushed: usize,
    stashes: usize,
    no_remote: bool,
    /// A merge or rebase that was started and never finished.
    unfinished: Option<&'static str>,
    error: Option<String>,
}

impl Stray {
    fn is_clean(&self) -> bool {
        // An empty repository without a remote has nothing to lose.
        self.uncommitted == 0
            && self.unpushed == 0
            && self.stashes == 0
            && self.unfinished.is_none()
            && self.error.is_none()
    }

    fn describe(&self) -> String {
        if let Some(error) = &self.error {
            return format!("could not check: {error}");
        }
        let mut parts = Vec::new();
        if self.uncommitted > 0 {
            parts.push(count(self.uncommitted, "uncommitted file"));
        }
        if self.unpushed > 0 {
            parts.push(count(self.unpushed, "unpushed commit"));
        }
        if self.stashes > 0 {
            parts.push(if self.stashes == 1 {
                "1 stash".into()
            } else {
                format!("{} stashes", self.stashes)
            });
        }
        if let Some(name) = self.unfinished {
            parts.push(format!("unfinished {name}"));
        }
        if self.no_remote {
            parts.push("no remote".into());
        }
        if parts.is_empty() {
            parts.push("nothing at risk".into());
        }
        parts.join(", ")
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("git-stray: {error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, String> {
    let (mut folder, mut depth, mut all, mut paths) = (None, 6usize, false, false);
    let mut skip: Vec<String> = SKIPPED.iter().map(|name| name.to_string()).collect();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match &*arg.to_string_lossy() {
            "-d" | "--depth" => {
                let value = args.next().unwrap_or_default();
                depth = value
                    .to_string_lossy()
                    .parse()
                    .map_err(|_| "--depth needs a whole number".to_string())?;
            }
            "-a" | "--all" => all = true,
            "-p" | "--paths" => paths = true,
            "-s" | "--skip" => {
                let name = args.next().ok_or("--skip needs a folder name")?;
                skip.push(name.to_string_lossy().trim_end_matches('/').to_string());
            }
            "-h" | "--help" => return print(HELP).map(|()| true),
            "-V" | "--version" => {
                return print(concat!("git-stray ", env!("CARGO_PKG_VERSION"), "\n")).map(|()| true)
            }
            other if other.starts_with('-') => return Err(format!("unknown option '{other}'")),
            _ if folder.is_none() => folder = Some(PathBuf::from(arg)),
            _ => return Err("give only one folder".into()),
        }
    }
    let folder = folder.unwrap_or_else(|| PathBuf::from("."));
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    Command::new("git").arg("--version").output().map_err(|error| format!("could not run git: {error}"))?;

    let mut repos = Vec::new();
    find(&folder, depth, &skip, &mut repos);
    repos.sort();
    let results = inspect_all(&repos);

    let stray = results.iter().filter(|result| !result.is_clean()).count();
    let mut out = String::new();
    let shown: Vec<(String, &Stray)> = repos
        .iter()
        .zip(&results)
        .filter(|(_, result)| !result.is_clean() || (all && !paths))
        .map(|(path, result)| {
            let short = path.strip_prefix(&folder).unwrap_or(path);
            let short = if paths || short.as_os_str().is_empty() { path } else { short };
            (short.display().to_string(), result)
        })
        .collect();
    if paths {
        shown.iter().for_each(|(path, _)| {
            let _ = writeln!(out, "{path}");
        });
    } else {
        let width = shown.iter().map(|(path, _)| path.chars().count()).max().unwrap_or(0).min(60);
        for (path, result) in &shown {
            let _ = writeln!(out, "{path:<width$}  {}", result.describe());
        }
        if !shown.is_empty() {
            out.push('\n');
        }
        let total = if repos.len() == 1 {
            "1 repository".to_string()
        } else {
            format!("{} repositories", repos.len())
        };
        let _ = writeln!(out, "{total} checked, {stray} with work only on this computer.");
    }
    print(&out)?;
    Ok(stray == 0)
}

fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

fn find(folder: &Path, depth: usize, skip: &[String], repos: &mut Vec<PathBuf>) {
    // `.git` is a file in submodules and extra worktrees.
    if folder.join(".git").exists() {
        repos.push(folder.to_path_buf());
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // `file_type` does not follow links, so loops are impossible.
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_folder && !name.starts_with('.') && !skip.iter().any(|skipped| *skipped == name) {
            find(&entry.path(), depth - 1, skip, repos);
        }
    }
}

/// Checks several repositories at once, keeping the results in order.
fn inspect_all(repos: &[PathBuf]) -> Vec<Stray> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Stray)>> = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(repo) = repos.get(index) else { break };
                let result =
                    inspect(repo).unwrap_or_else(|error| Stray { error: Some(error), ..Stray::default() });
                results.lock().unwrap().push((index, result));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn inspect(repo: &Path) -> Result<Stray, String> {
    let folder = PathBuf::from(git(repo, &["rev-parse", "--absolute-git-dir"])?.trim_end_matches('\n'));
    let unfinished = [
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ]
    .iter()
    .find(|(file, _)| folder.join(file).exists())
    .map(|(_, name)| *name);
    let status = git(repo, &["status", "--porcelain", "-z", "--no-renames", "--untracked-files=normal"])?;
    // Counts commits on any local branch, or a detached HEAD, that no remote has.
    let has_commits = git(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let mut query = vec!["rev-list", "--count", "--branches"];
    if has_commits {
        query.push("HEAD");
    }
    query.extend(["--not", "--remotes"]);
    let unpushed = git(repo, &query)?.trim().parse().unwrap_or(0);
    Ok(Stray {
        uncommitted: status.split('\0').filter(|line| !line.is_empty()).count(),
        unpushed,
        stashes: git(repo, &["stash", "list"])?.lines().count(),
        no_remote: git(repo, &["remote"])?.trim().is_empty(),
        unfinished,
        error: None,
    })
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        // Repositories can name a program here that git would run.
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        // Do not refresh the index, so nothing on disk is touched.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    Err(reason.lines().next().unwrap_or("git failed").trim_start_matches("fatal: ").to_string())
}

/// Like `print!`, but piping into `head` ends quietly instead of crashing.
fn print(text: &str) -> Result<(), String> {
    match io::stdout().lock().write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}
