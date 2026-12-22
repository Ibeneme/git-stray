use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("git-stray-{}-{number}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        Folder(root)
    }

    /// A repository with one commit that is already on its remote.
    fn pushed_repo(&self, name: &str) -> PathBuf {
        let remote = self.0.join(format!(".remotes/{name}.git"));
        fs::create_dir_all(&remote).unwrap();
        git(&remote, &["init", "--quiet", "--bare"]);
        let repo = self.0.join(name);
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(repo.join("a.txt"), "one").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "--quiet", "-m", "Add a file"]);
        git(&repo, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(&repo, &["push", "--quiet", "origin", "main"]);
        repo
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        let output =
            Command::new(env!("CARGO_BIN_EXE_git-stray")).current_dir(&self.0).args(args).output().unwrap();
        (output.status.code().unwrap(), String::from_utf8(output.stdout).unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn pushed_work_is_safe() {
    let folder = Folder::new();
    folder.pushed_repo("safe");
    assert_eq!(folder.run(&[]), (0, "1 repository checked, 0 with work only on this computer.\n".into()));
    assert!(folder.run(&["--all"]).1.contains("safe  nothing at risk"));
}

#[test]
fn finds_every_kind_of_stray_work() {
    let folder = Folder::new();
    let repo = folder.pushed_repo("work/app");
    fs::write(repo.join("a.txt"), "stashed").unwrap();
    git(&repo, &["stash", "--quiet"]);
    git(&repo, &["switch", "--quiet", "--create", "idea"]);
    git(&repo, &["commit", "--quiet", "--allow-empty", "-m", "Try an idea"]);
    git(&repo, &["switch", "--quiet", "main"]);
    fs::write(repo.join("new.txt"), "new").unwrap();
    let (code, text) = folder.run(&[]);
    assert_eq!(code, 1);
    assert!(text.contains("work/app  1 uncommitted file, 1 unpushed commit, 1 stash"), "{text}");
    assert_eq!(folder.run(&["--paths"]).1, "./work/app\n");
}

#[test]
fn commits_on_a_detached_head_count() {
    let folder = Folder::new();
    let repo = folder.pushed_repo("app");
    git(&repo, &["switch", "--quiet", "--detach"]);
    git(&repo, &["commit", "--quiet", "--allow-empty", "-m", "Easy to lose"]);
    assert!(folder.run(&[]).1.contains("1 unpushed commit"));
}

#[test]
fn a_repository_with_no_remote_is_reported() {
    let folder = Folder::new();
    let repo = folder.0.join("local");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "--quiet"]);
    assert_eq!(folder.run(&[]).0, 0, "an empty repository has nothing to lose");
    git(&repo, &["commit", "--quiet", "--allow-empty", "-m", "Start the project"]);
    let (code, text) = folder.run(&[]);
    assert_eq!(code, 1);
    assert!(text.contains("local  1 unpushed commit, no remote"), "{text}");
}

#[test]
fn depth_limits_the_search_and_bad_input_fails() {
    let folder = Folder::new();
    folder.pushed_repo("a/b/c");
    assert!(folder.run(&["--depth", "2"]).1.starts_with("0 repositories"));
    assert!(folder.run(&["--depth", "3"]).1.starts_with("1 repository"));
    assert_eq!(folder.run(&["--depth", "x"]).0, 2);
    assert_eq!(folder.run(&["missing"]).0, 2);
}

#[test]
fn folders_can_be_skipped() {
    let folder = Folder::new();
    fs::write(folder.pushed_repo("archive/old").join("new.txt"), "new").unwrap();
    assert_eq!(folder.run(&[]).0, 1);
    assert_eq!(
        folder.run(&["--skip", "archive"]),
        (0, "0 repositories checked, 0 with work only on this computer.\n".into())
    );
}

#[test]
fn an_unfinished_merge_is_reported() {
    let folder = Folder::new();
    let repo = folder.pushed_repo("app");
    git(&repo, &["switch", "--quiet", "--create", "side"]);
    git(&repo, &["commit", "--quiet", "--allow-empty", "-m", "Side"]);
    git(&repo, &["switch", "--quiet", "main"]);
    git(&repo, &["merge", "--quiet", "--no-ff", "--no-commit", "side"]);
    assert!(folder.run(&[]).1.contains("unfinished merge"));
}
