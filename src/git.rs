use std::{
    ffi::OsString,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub original: Option<PathBuf>,
    pub code: char,
}

impl Change {
    fn paths(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.path.as_path()).chain(
            self.original
                .as_deref()
                .filter(|_| matches!(self.code, 'R' | 'C')),
        )
    }
}

pub struct Status {
    pub root: PathBuf,
    pub branch: String,
    pub unborn: bool,
    pub staged: Vec<Change>,
    pub working: Vec<Change>,
    pub conflicts: Vec<Change>,
}

pub enum Operation {
    Stage(Vec<Change>),
    Unstage(Vec<Change>),
    Commit(String),
}

pub fn status(folder: &Path) -> io::Result<Status> {
    let root = run(folder, &["rev-parse", "--show-toplevel"])?;
    let root = PathBuf::from(String::from_utf8_lossy(&root).trim_end_matches(['\r', '\n']));
    let output = run(
        &root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    parse_status(root, &output)
}

fn parse_status(root: PathBuf, output: &[u8]) -> io::Result<Status> {
    let text = std::str::from_utf8(output).map_err(io::Error::other)?;
    let mut result = Status {
        root,
        branch: String::new(),
        unborn: false,
        staged: Vec::new(),
        working: Vec::new(),
        conflicts: Vec::new(),
    };
    let mut records = text.split_terminator('\0');
    while let Some(record) = records.next() {
        if let Some(branch) = record.strip_prefix("# branch.head ") {
            result.branch = if branch == "(detached)" {
                "Detached HEAD"
            } else {
                branch
            }
            .into();
        } else if record == "# branch.oid (initial)" {
            result.unborn = true;
        } else if let Some(path) = record.strip_prefix("? ") {
            result.working.push(Change {
                path: path.into(),
                original: None,
                code: '?',
            });
        } else if let Some(kind) = record.as_bytes().first()
            && let Some(fields) = match kind {
                b'1' => Some(9),
                b'2' => Some(10),
                b'u' => Some(11),
                _ => None,
            }
        {
            let mut parts = record.splitn(fields, ' ');
            let codes = parts.nth(1).unwrap_or_default().as_bytes();
            let path = parts
                .nth(fields - 3)
                .ok_or_else(|| io::Error::other("Incomplete Git status entry"))?;
            let original = if *kind == b'2' {
                Some(PathBuf::from(records.next().ok_or_else(|| {
                    io::Error::other("Incomplete Git rename entry")
                })?))
            } else {
                None
            };
            let change = |code| Change {
                path: path.into(),
                original: original.clone(),
                code,
            };
            if *kind == b'u' {
                result.conflicts.push(change('!'));
                continue;
            }
            if let [staged, working] = codes {
                if *staged != b'.' {
                    result.staged.push(change(char::from(*staged)));
                }
                if *working != b'.' {
                    result.working.push(change(char::from(*working)));
                }
            }
        }
    }
    Ok(result)
}

pub fn apply(root: &Path, unborn: bool, operation: Operation) -> io::Result<()> {
    match operation {
        Operation::Stage(changes) => set_paths(root, &["add", "-A"], &changes),
        Operation::Unstage(changes) if unborn => {
            set_paths(root, &["rm", "--cached", "-f"], &changes)
        }
        Operation::Unstage(changes) => set_paths(root, &["restore", "--staged"], &changes),
        Operation::Commit(message) => {
            run(root, &["commit", "-m", &message])?;
            Ok(())
        }
    }
}

fn set_paths(root: &Path, args: &[&str], changes: &[Change]) -> io::Result<()> {
    let mut paths = Vec::new();
    for path in changes.iter().flat_map(Change::paths) {
        paths.extend_from_slice(path.as_os_str().as_encoded_bytes());
        paths.push(0);
    }
    let mut input = tempfile::tempfile()?;
    input.write_all(&paths)?;
    use std::io::Seek;
    input.rewind()?;
    let output = command(root)
        .args(args)
        .args(["--pathspec-from-file=-", "--pathspec-file-nul"])
        .stdin(input)
        .output()?;
    checked(output, false)?;
    Ok(())
}

pub fn diff(root: &Path, change: &Change, staged: bool) -> io::Result<String> {
    let untracked = change.code == '?';
    let mut args = vec![
        OsString::from("diff"),
        "--no-color".into(),
        "--no-ext-diff".into(),
        "--no-textconv".into(),
    ];
    if staged {
        args.push("--cached".into());
    }
    if untracked {
        args.push("--no-index".into());
    }
    args.push("--".into());
    if untracked {
        args.push("/dev/null".into());
    }
    args.extend(change.paths().map(|path| path.as_os_str().to_owned()));
    let mut stderr = tempfile::tempfile()?;
    let mut child = command(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(stderr.try_clone()?)
        .spawn()?;
    const LIMIT: u64 = 256 * 1024;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes);
    let truncated = bytes.len() as u64 > LIMIT;
    if truncated || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    if truncated {
        bytes.truncate(LIMIT as usize);
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        text.push_str("\n\nDiff truncated at 256 KiB.");
        return Ok(text);
    }
    use std::io::Seek;
    stderr.rewind()?;
    let mut errors = Vec::new();
    stderr.take(16 * 1024).read_to_end(&mut errors)?;
    let output = checked(
        Output {
            status,
            stdout: bytes,
            stderr: errors,
        },
        untracked,
    )?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

fn command(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(root)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
        ])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        git.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    git
}

fn run(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    checked(command(root).args(args).output()?, false)
}

fn checked(output: Output, allow_difference: bool) -> io::Result<Vec<u8>> {
    if output.status.success() || (allow_difference && output.status.code() == Some(1)) {
        Ok(output.stdout)
    } else {
        let detail = String::from_utf8_lossy(&output.stderr);
        Err(io::Error::other(if detail.trim().is_empty() {
            format!("Git exited with {}", output.status)
        } else {
            detail.trim().to_owned()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn git_workflow_preserves_unstaged_edits_and_uses_literal_paths() -> io::Result<()> {
        if Command::new("git").arg("--version").output().is_err() {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        run(root, &["init", "--initial-branch=main"])?;
        run(root, &["config", "user.name", "Copperline Test"])?;
        run(root, &["config", "user.email", "test@example.invalid"])?;
        run(root, &["config", "commit.gpgsign", "false"])?;
        let filename = "a [literal].txt";
        let file = root.join(filename);
        fs::write(&file, "first line\n")?;
        let first = status(root)?;
        assert!(first.unborn);
        assert_eq!(first.branch, "main");
        assert_eq!(first.working[0].path, Path::new(filename));
        assert!(diff(&first.root, &first.working[0], false)?.contains("+first line"));
        apply(root, true, Operation::Stage(first.working))?;
        apply(root, true, Operation::Unstage(status(root)?.staged))?;
        assert_eq!(fs::read_to_string(&file)?, "first line\n");
        apply(root, true, Operation::Stage(status(root)?.working))?;
        fs::write(&file, "first line\nunstaged line\n")?;
        let both = status(root)?;
        assert!(diff(root, &both.staged[0], true)?.contains("+first line"));
        assert!(diff(root, &both.working[0], false)?.contains("+unstaged line"));
        apply(root, true, Operation::Commit("Initial snapshot".into()))?;
        assert_eq!(
            String::from_utf8_lossy(&run(root, &["show", "HEAD:a [literal].txt"])?).trim(),
            "first line"
        );
        assert_eq!(status(root)?.working.len(), 1);
        fs::write(&file, "first line\n")?;
        run(root, &["mv", "--", filename, "renamed.txt"])?;
        let renamed = status(root)?;
        assert_eq!(
            renamed.staged[0].original.as_deref(),
            Some(Path::new(filename))
        );
        apply(root, false, Operation::Unstage(renamed.staged))?;
        assert!(root.join("renamed.txt").exists());
        assert!(status(root)?.staged.is_empty());
        Ok(())
    }
}
