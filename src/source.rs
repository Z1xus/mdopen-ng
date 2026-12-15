use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use crate::paths::{LIMIT, valid};

pub enum Source {
    Files(PathBuf),
    Git {
        root: PathBuf,
        commit: String,
    },
    #[cfg(feature = "github")]
    GitHub(crate::github::Repository),
}

pub enum Content {
    Bytes(Vec<u8>),
    Directory(Vec<String>),
}

pub fn git(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new("git")
        .env("GIT_NO_LAZY_FETCH", "1")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "unknown Git ref or path",
        ));
    }
    Ok(output.stdout)
}

fn workspace(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| p.join(".git").exists())
}

fn relative(root: &Path, file: &Path) -> io::Result<String> {
    let path = file.strip_prefix(root).map_err(|_| {
        io::Error::other(format!(
            "{} is outside {}. Set --root to a common directory",
            file.display(),
            root.display()
        ))
    })?;
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::other("expected a UTF-8 path"))?
        .replace(std::path::MAIN_SEPARATOR, "/");
    if !valid(&path) {
        return Err(io::Error::other("invalid path"));
    }
    Ok(path)
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            result.pop();
        } else {
            result.push(component);
        }
    }
    result
}

fn select_root(
    paths: &[PathBuf],
    base: &Path,
    cwd: &Path,
    explicit: bool,
    git: bool,
) -> io::Result<PathBuf> {
    let first = paths.first().map_or(base, PathBuf::as_path);
    let repo = workspace(first);
    if git {
        return repo
            .map(Path::to_owned)
            .ok_or_else(|| io::Error::other("--ref needs a Git checkout"));
    }
    if explicit {
        return Ok(base.to_owned());
    }
    if let Some(repo) = repo.filter(|r| paths.iter().all(|p| p.starts_with(r))) {
        return Ok(repo.to_owned());
    }
    if paths.iter().all(|p| p.starts_with(cwd)) {
        return Ok(cwd.to_owned());
    }
    Ok(if first.is_dir() {
        first
    } else {
        first.parent().unwrap_or(first)
    }
    .to_owned())
}

impl Source {
    pub fn local(
        root: Option<PathBuf>,
        reference: Option<&str>,
        files: &mut [String],
    ) -> io::Result<Self> {
        let cwd = env::current_dir()?.canonicalize()?;
        let base = match &root {
            Some(path) => path.canonicalize()?,
            None => cwd.clone(),
        };
        let paths = files
            .iter()
            .map(|file| {
                let path = base.join(file);
                if reference.is_some() {
                    Ok(normalize(&path))
                } else {
                    path.canonicalize()
                }
            })
            .collect::<io::Result<Vec<_>>>()?;
        let root = select_root(&paths, &base, &cwd, root.is_some(), reference.is_some())?;
        for (file, path) in files.iter_mut().zip(paths) {
            *file = relative(&root, &path)?;
        }
        if let Some(reference) = reference {
            let rev = format!("{reference}^{{commit}}");
            let hash = git(&root, &["rev-parse", "--verify", "--end-of-options", &rev])?;
            let commit = String::from_utf8_lossy(&hash).trim().to_owned();
            Ok(Self::Git { root, commit })
        } else {
            Ok(Self::Files(root))
        }
    }

    pub fn read(&self, path: &str) -> io::Result<Content> {
        if !valid(path)
            || Path::new(path)
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        match self {
            Self::Files(root) => from_disk(root, path),
            Self::Git { root, commit } => from_git(root, commit, path),
            #[cfg(feature = "github")]
            Self::GitHub(_) if path.is_empty() => Ok(Content::Directory(vec!["README.md".into()])),
            #[cfg(feature = "github")]
            Self::GitHub(repo) => repo.read(path).map(Content::Bytes),
        }
    }
}

fn from_disk(root: &Path, path: &str) -> io::Result<Content> {
    let file = root.join(path).canonicalize()?;
    if !file.starts_with(root) || relative(root, &file).is_err() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let meta = file.metadata()?;
    if meta.is_dir() {
        let mut names = Vec::new();
        for entry in file.read_dir()? {
            let entry = entry?;
            if let Some(name) = entry.file_name().to_str().filter(|n| !n.starts_with('.')) {
                names.push(if entry.file_type()?.is_dir() {
                    format!("{name}/")
                } else {
                    name.to_string()
                });
            }
        }
        return Ok(Content::Directory(names));
    }
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    fs::read(file).map(Content::Bytes)
}

fn from_git(root: &Path, commit: &str, path: &str) -> io::Result<Content> {
    let object = format!("{commit}:{path}");
    let kind = git(root, &["cat-file", "-t", &object])?;
    if kind.starts_with(b"tree") {
        let list = git(root, &["ls-tree", "-z", &object])?;
        let names = std::str::from_utf8(&list)
            .map_err(io::Error::other)?
            .split_terminator('\0')
            .filter_map(|row| row.split_once('\t'))
            .filter(|(_, name)| !name.starts_with('.'))
            .map(|(meta, name)| {
                if meta.contains(" tree ") {
                    format!("{name}/")
                } else {
                    name.to_string()
                }
            })
            .collect();
        return Ok(Content::Directory(names));
    }
    let size = git(root, &["cat-file", "-s", &object])?;
    if String::from_utf8_lossy(&size)
        .trim()
        .parse::<u64>()
        .unwrap_or(u64::MAX)
        > LIMIT
    {
        return Err(ErrorKind::InvalidData.into());
    }
    git(root, &["cat-file", "blob", &object]).map(Content::Bytes)
}
