# git-stray

**Finds work that exists only on your computer.**

[![CI](https://github.com/Ibeneme/git-stray/actions/workflows/ci.yml/badge.svg)](https://github.com/Ibeneme/git-stray/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

```console
$ git stray ~/projects
notes  1 unpushed commit, no remote
shop   2 uncommitted files, 1 unpushed commit

3 repositories checked, 2 with work only on this computer.
```

Before you wipe a laptop, or just before the weekend, find out what would be lost. `git-stray` looks through every git repository in a folder and lists uncommitted files, unpushed commits, stashes and projects with no remote.

- **Read-only.** It never changes, fetches or uploads anything.
- **Checks every branch**, not only the one you are on.
- **Quick**, because it checks several repositories at once.

## Install

You need [Rust 1.85 or newer](https://rustup.rs), and git. It is one small program with no other crates.

```sh
cargo install --locked --git https://github.com/Ibeneme/git-stray
```

Git picks it up as a command, so `git stray` works anywhere. For help, use `git stray -h`.

## Usage

```sh
git stray                     # look in the current folder
git stray ~/projects          # look somewhere else
git stray --all               # also list repositories that are safe
git stray --paths             # only paths, for scripts
git stray --skip archive        # leave out folders with this name
git stray --depth 3           # do not look as deep
```

Exit codes: `0` fine, `1` stray work found, `2` something went wrong.

## Good to know

- "Unpushed" compares with what your computer last saw on the remote. Run `git fetch` first for the latest.
- Ignored files, such as `.env`, are not listed. Back those up yourself.
- Hidden folders and folders such as `node_modules` are skipped.

## Related tools

- [git-grump](https://github.com/Ibeneme/git-grump) grades your commit messages, and grumbles about the bad ones
- [envowed](https://github.com/Ibeneme/envowed) finds undocumented environment variables
- [casetrap](https://github.com/Ibeneme/casetrap) finds file name case mistakes that break on Linux
- [git-heavy](https://github.com/Ibeneme/git-heavy) finds what makes a repository big
- [localegap](https://github.com/Ibeneme/localegap) finds missing translations
- [mdsnag](https://github.com/Ibeneme/mdsnag) finds broken links in Markdown

## Contributing

Bug reports and pull requests are welcome. Please run this first:

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

## License

[MIT](LICENSE)
