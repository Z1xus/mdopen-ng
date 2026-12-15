use crate::paths::{LIMIT, valid};
use crate::source::{Source, git};
use base64::{Engine, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Assets {
    root: PathBuf,
    repo: String,
    blobs: Mutex<HashSet<String>>,
}

fn github(remote: &str) -> Option<&str> {
    let remote = remote.trim_end_matches('/');
    let path = remote
        .strip_prefix("git@github.com:")
        .or_else(|| remote.strip_prefix("ssh://git@github.com/"))
        .or_else(|| remote.strip_prefix("https://github.com/"))?;
    Some(path.strip_suffix(".git").unwrap_or(path))
}

fn location<'a>(url: &'a str, repo: &str) -> Option<&'a str> {
    let raw = url.strip_prefix("https://raw.githubusercontent.com/");
    let path = raw.or_else(|| url.strip_prefix("https://github.com/"))?;
    let (name, rest) = path.split_at_checked(repo.len())?;
    if !name.eq_ignore_ascii_case(repo) {
        return None;
    }
    let rest = rest.strip_prefix('/')?;
    let rest = if raw.is_some() {
        rest
    } else {
        rest.strip_prefix("raw/")
            .or_else(|| rest.strip_prefix("blob/"))?
    };
    rest.split(['?', '#']).next()
}

impl Assets {
    pub fn new(source: &Source, name: Option<String>) -> io::Result<Option<Self>> {
        let root = match source {
            Source::Files(root) | Source::Git { root, .. } if root.join(".git").exists() => root,
            _ if name.is_some() => {
                return Err(io::Error::other("--local-repo needs a Git checkout"));
            }
            _ => return Ok(None),
        };
        let repo = match name {
            Some(name) => name,
            None => {
                let Ok(raw) = git(root, &["config", "--get", "remote.origin.url"]) else {
                    return Ok(None);
                };
                let remote = String::from_utf8_lossy(&raw);
                let Some(repo) = github(remote.trim()) else {
                    return Ok(None);
                };
                repo.to_owned()
            }
        };
        if !crate::paths::repository(&repo) {
            return Err(io::Error::other("expected OWNER/REPO"));
        }
        Ok(Some(Self {
            root: root.clone(),
            repo,
            blobs: Mutex::default(),
        }))
    }

    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        if !self.blobs.lock().unwrap().contains(name) {
            return Err(ErrorKind::NotFound.into());
        }
        let (oid, _) = name.split_once('.').ok_or(ErrorKind::NotFound)?;
        git(&self.root, &["cat-file", "blob", oid])
    }

    fn media(&self, url: &str, refs: &[(&str, &str)], embed: bool) -> Option<String> {
        let path = location(url, &self.repo)?;
        let decoded = percent_decode_str(path).decode_utf8().ok()?;
        let path = decoded.as_ref();
        if !valid(path) {
            return None;
        }
        let (reference, file) = refs.iter().find_map(|&(reference, short)| {
            let rest = path
                .strip_prefix(reference)
                .or_else(|| path.strip_prefix(short))?;
            Some((reference, rest.strip_prefix('/')?))
        })?;
        let (_, ext) = file.rsplit_once('.')?;
        let mime = mime_guess::from_ext(ext).first_raw()?;
        if !mime.starts_with("image/") && !mime.starts_with("video/") {
            return None;
        }
        let result = git(
            &self.root,
            &[
                "--literal-pathspecs",
                "ls-tree",
                "-lz",
                reference,
                "--",
                file,
            ],
        )
        .ok()?;
        let (meta, found) = std::str::from_utf8(&result).ok()?.split_once('\t')?;
        if !meta.starts_with("100") || found.strip_suffix('\0')? != file {
            return None;
        }
        let mut fields = meta.split_whitespace();
        let oid = fields.nth(2)?;
        if fields.next()?.parse::<u64>().ok()? > LIMIT {
            return None;
        }
        if embed {
            let data = git(&self.root, &["cat-file", "blob", oid]).ok()?;
            Some(format!("data:{mime};base64,{}", STANDARD.encode(data)))
        } else {
            let name = format!("{oid}.{ext}");
            self.blobs.lock().unwrap().insert(name.clone());
            Some(format!("/.mdopen/media/{name}"))
        }
    }

    pub fn rewrite(&self, html: &mut String, embed: bool) {
        if !html.contains("githubusercontent.com/") && !html.contains("github.com/") {
            return;
        }
        let Ok(raw) = git(
            &self.root,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/tags",
                "refs/remotes/origin",
            ],
        ) else {
            return;
        };
        let Ok(names) = std::str::from_utf8(&raw) else {
            return;
        };
        let mut refs: Vec<_> = names
            .lines()
            .filter_map(|reference| {
                let short = reference
                    .strip_prefix("refs/heads/")
                    .or_else(|| reference.strip_prefix("refs/tags/"))
                    .or_else(|| reference.strip_prefix("refs/remotes/origin/"))?;
                Some((reference, short))
            })
            .collect();
        refs.sort_by_key(|(_, short)| std::cmp::Reverse(short.len()));
        let mut changes = Vec::new();
        let body = html
            .split_once("</article>")
            .map_or(html.as_str(), |(body, _)| body);
        for (offset, _) in body.match_indices('<') {
            let tag = &body[offset..];
            if !["<img ", "<source ", "<video ", "<a "]
                .iter()
                .any(|prefix| tag.starts_with(prefix))
            {
                continue;
            }
            let Some((tag, _)) = tag.split_once('>') else {
                continue;
            };
            for (at, _) in tag.match_indices("=\"") {
                let key = tag[..at].rsplit_once(' ').map(|(_, key)| key);
                let Some(key @ ("src" | "srcset" | "poster" | "href")) = key else {
                    continue;
                };
                let start = at + 2;
                let Some((value, _)) = tag[start..].split_once('"') else {
                    continue;
                };
                if !value.contains("https://") {
                    continue;
                }
                let mut i = offset + start;
                for part in value.split_inclusive(|c| key == "srcset" && c == ',') {
                    i += part.len();
                    let trimmed = part.trim_start();
                    let url = if key == "srcset" {
                        trimmed.split([',', ' ']).next().unwrap_or_default()
                    } else {
                        trimmed
                    };
                    if let Some(local) =
                        self.media(&html_escape::decode_html_entities(url), &refs, embed)
                    {
                        let j = i - trimmed.len();
                        changes.push((j..j + url.len(), local));
                    }
                }
            }
        }
        for (range, local) in changes.into_iter().rev() {
            html.replace_range(range, &local);
        }
    }
}
