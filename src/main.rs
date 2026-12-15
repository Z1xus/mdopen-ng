mod assets;
#[cfg(feature = "github")]
mod github;
mod paths;
mod server;
mod source;

use mdopen_ng::{Theme, page};
use source::{Content, Source};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

const HELP: &str = "mdopen-ng [options] [files...]
  --html                 Print one HTML document. Use - for stdin
  --root DIR             Serve paths relative to this directory
  --ref REV              Preview a branch, tag or commit without checkout
  --theme auto|dark|light
  --reload               Reload when the local Markdown file changes
  --no-open              Only print the local URL
  -b, --browser PROGRAM  Open with a specific browser
  -p, --port PORT        Listen on this loopback port (default 0, automatic)
  --host ADDRESS         IPv4 or IPv6 loopback address
  --local-repo OWNER/REPO  Match GitHub media to this checkout without a remote
  --repo OWNER/REPO      Read a GitHub repository (github feature)
  --private              Use a stored GitHub App login with --repo
  login [CLIENT_ID]      Sign in with the configured GitHub App or override its ID
  logout                 Delete the stored login";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() {
    if let Err(error) = run() {
        eprintln!("mdopen-ng: {error}");
        std::process::exit(1);
    }
}

fn write_html(html: &str) -> io::Result<()> {
    match io::stdout().write_all(html.as_bytes()) {
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

fn run() -> Result<()> {
    let mut files = Vec::new();
    let mut host = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut port = 0;
    let mut browser = Some(String::new());
    let mut theme = Theme::Auto;
    let mut html = false;
    let mut reload = false;
    let mut private = false;
    let mut root = None;
    let mut reference = None;
    let mut repo = None;
    let mut local_repo = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let (key, value) = arg.split_once('=').unwrap_or((&arg, ""));
        let mut next = || {
            if value.is_empty() {
                args.next().ok_or("missing option value")
            } else {
                Ok(value.to_owned())
            }
        };
        match key {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-v" | "--version" => {
                println!("{}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--html" => html = true,
            "--no-open" => browser = None,
            "-b" | "--browser" => browser = Some(next()?),
            "--host" => host = next()?.parse()?,
            "-p" | "--port" => port = next()?.parse()?,
            "--root" => root = Some(PathBuf::from(next()?)),
            "--ref" => reference = Some(next()?),
            "--local-repo" => local_repo = Some(next()?),
            "--repo" => repo = Some(next()?),
            "--private" => private = true,
            "--theme" => {
                theme = match next()?.as_str() {
                    "auto" => Theme::Auto,
                    "dark" => Theme::Dark,
                    "light" => Theme::Light,
                    _ => return Err("expected auto, light or dark".into()),
                }
            }
            "--reload" => reload = true,
            "--no-reload" => reload = false,
            "--" => {
                files.extend(args);
                break;
            }
            "login" | "logout" if files.is_empty() => {
                #[cfg(feature = "github")]
                return if key == "login" {
                    let id = if value.is_empty() {
                        args.next()
                    } else {
                        Some(value.to_owned())
                    };
                    github::login(id, browser.as_deref()).map(drop)
                } else {
                    github::logout()
                };
                #[cfg(not(feature = "github"))]
                return Err("rebuild with --features github for GitHub access".into());
            }
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(format!("unknown option {arg}").into());
            }
            _ => files.push(arg),
        }
    }
    if !host.is_loopback() {
        return Err("only loopback addresses are supported".into());
    }
    if reload && (repo.is_some() || reference.is_some()) {
        return Err("--reload requires files in the working tree".into());
    }
    if files == ["-"] {
        let mut md = String::new();
        io::stdin().read_to_string(&mut md)?;
        write_html(&page(&md, "stdin", theme))?;
        return Ok(());
    }
    if private && repo.is_none() {
        return Err("--private requires --repo".into());
    }
    let source = if let Some(name) = repo {
        if root.is_some() {
            return Err("--root and --repo cannot be combined".into());
        }
        #[cfg(not(feature = "github"))]
        return Err(format!("rebuild with --features github to read {name}").into());
        #[cfg(feature = "github")]
        {
            if files.is_empty() {
                files.push("README.md".to_string())
            }
            Source::GitHub(github::Repository::new(
                name,
                reference,
                private,
                browser.as_deref(),
            )?)
        }
    } else {
        if files.is_empty() && !html {
            files.push(".".into());
        }
        Source::local(root, reference.as_deref(), &mut files)?
    };
    let assets = assets::Assets::new(&source, local_repo)?;
    if html {
        let [file] = files.as_slice() else {
            return Err("--html requires one file or -".into());
        };
        let Content::Bytes(data) = source.read(file)? else {
            return Err("expected a file".into());
        };
        let mut html = page(std::str::from_utf8(&data)?, file, theme);
        if let Some(assets) = assets {
            assets.rewrite(&mut html, true);
        }
        write_html(&html)?;
    } else {
        server::serve(
            source,
            assets,
            (host, port).into(),
            theme,
            reload,
            &files,
            browser.as_deref(),
        )?;
    }
    Ok(())
}
