use crate::assets::Assets;
use crate::paths::encode;
use crate::source::{Content, Source};
use mdopen_ng::{HIGHLIGHT, Theme, preview};
use percent_encoding::percent_decode_str;
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Cursor, ErrorKind, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Request, Response, Server};

type Bytes = Arc<[u8]>;
type Reply = Response<Cursor<Bytes>>;

fn header(key: &str, value: &str) -> Header {
    Header::from_bytes(key, value).unwrap()
}

fn reply(code: u16, mime: &str, body: impl Into<Bytes>) -> Reply {
    let bytes = body.into();
    let size = bytes.len();
    Response::new(
        code.into(),
        vec![
            header("Content-Type", mime),
            header("X-Content-Type-Options", "nosniff"),
            header(
                "Cache-Control",
                match mime {
                    "text/css; charset=utf-8" | "text/javascript; charset=utf-8" => {
                        "private, max-age=3600"
                    }
                    _ => "private, no-cache",
                },
            ),
            header("Referrer-Policy", "no-referrer"),
            header("Cross-Origin-Resource-Policy", "same-origin"),
            header("X-Frame-Options", "DENY"),
        ],
        Cursor::new(bytes),
        Some(size),
        None,
    )
}

fn text(status: u16, message: &'static str) -> Reply {
    reply(status, "text/plain; charset=utf-8", message.as_bytes())
}

fn directory(path: &str, mut names: Vec<String>) -> Reply {
    names.sort_unstable();
    if let Some(name) = names
        .iter()
        .find(|name| name.eq_ignore_ascii_case("readme.md"))
    {
        let url = format!(
            "/{}{}",
            if path.is_empty() {
                String::new()
            } else {
                format!("{}/", encode(path))
            },
            encode(name)
        );
        return text(302, "README").with_header(header("Location", &url));
    }
    let mut list = String::from("<!doctype html><meta charset=utf-8><title>Files</title><ul>");
    for name in names {
        let label = name
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        list.push_str(&format!(
            "<li><a href=\"{}\">{label}</a></li>",
            encode(&name)
        ));
    }
    list.push_str("</ul>");
    reply(200, "text/html; charset=utf-8", list.into_bytes())
}

fn version(path: &str, data: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    path.hash(&mut hash);
    data.hash(&mut hash);
    hash.finish()
}

struct Preview {
    source: Source,
    assets: Option<Assets>,
    theme: Theme,
    reload: bool,
    pages: Mutex<VecDeque<(u64, Bytes)>>,
    css: Bytes,
    js: Bytes,
}

impl Preview {
    fn document(&self, path: &str, data: &[u8], request: &Request) -> io::Result<Reply> {
        let id = version(path, data);
        let tag = format!("\"{id:x}\"");
        let etag = header("ETag", &tag);
        if request
            .headers()
            .iter()
            .any(|h| h.field.equiv("If-None-Match") && h.value.as_str() == tag)
        {
            return Ok(text(304, "").with_header(etag));
        }
        let mime = "text/html; charset=utf-8";
        if let Some((_, bytes)) = self
            .pages
            .lock()
            .unwrap()
            .iter()
            .find(|(cached, _)| *cached == id)
        {
            return Ok(reply(200, mime, bytes.clone()).with_header(etag));
        }
        let markdown = std::str::from_utf8(data).map_err(|_| ErrorKind::InvalidData)?;
        let mut html = preview(markdown, path, self.theme);
        if let Some(assets) = &self.assets {
            assets.rewrite(&mut html, false);
        }
        if self.reload {
            let at = html.rfind("</script>").unwrap();
            html.insert_str(
                at,
                &format!(
                    r#"
setInterval(async () => {{
    const response = await fetch(location.href, {{method:"HEAD", cache:"no-store"}});
    if (response.ok && response.headers.get("ETag") !== '{tag}') location.reload();
}}, 800);
"#
                ),
            );
        }
        let bytes: Bytes = html.into_bytes().into();
        let mut pages = self.pages.lock().unwrap();
        pages.push_front((id, bytes.clone()));
        let mut size = 0;
        pages.retain(|(_, page)| {
            size += page.len();
            size <= 4 * 1024 * 1024
        });
        Ok(reply(200, mime, bytes).with_header(etag))
    }

    fn get(&self, request: &Request) -> io::Result<Reply> {
        if !matches!(request.method(), Method::Get | Method::Head) {
            return Ok(text(405, "GET and HEAD only"));
        }
        let raw = request
            .url()
            .split('?')
            .next()
            .unwrap()
            .trim_start_matches('/');
        let decoded = percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| ErrorKind::InvalidInput)?;
        let path = decoded.trim_end_matches('/');
        match path {
            ".mdopen/theme.css" => {
                return Ok(reply(200, "text/css; charset=utf-8", self.css.clone()));
            }
            ".mdopen/highlight.js" => {
                return Ok(reply(
                    200,
                    "text/javascript; charset=utf-8",
                    self.js.clone(),
                ));
            }
            _ => {}
        }
        let content = match (path.strip_prefix(".mdopen/media/"), &self.assets) {
            (Some(name), Some(assets)) => Content::Bytes(assets.read(name)?),
            _ => self.source.read(path)?,
        };
        let data = match content {
            Content::Bytes(bytes) => bytes,
            Content::Directory(names) => {
                if !raw.is_empty() && !raw.ends_with('/') {
                    return Ok(text(301, "Directory")
                        .with_header(header("Location", &format!("/{}/", encode(path)))));
                }
                return Ok(directory(path, names));
            }
        };
        let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if matches!(ext.as_str(), "md" | "markdown" | "mdown" | "mkd" | "mkdn") {
            return self.document(path, &data, request);
        }
        let mime = mime_guess::from_ext(&ext)
            .first_raw()
            .unwrap_or("application/octet-stream");
        let mime = if mime.starts_with("text/") {
            "text/plain; charset=utf-8"
        } else {
            mime
        };
        Ok(reply(200, mime, data).with_header(header(
            "Content-Security-Policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        )))
    }
}

fn send(req: Request, response: Reply) -> io::Result<()> {
    let size = response.data_length().unwrap_or_default();
    if size > 512 * 1024 {
        return req.respond(response);
    }
    let mut buffer = Vec::with_capacity(size + 512);
    response.with_chunked_threshold(usize::MAX).raw_print(
        &mut buffer,
        req.http_version().clone(),
        req.headers(),
        req.method() == &Method::Head,
        None,
    )?;
    let mut stream = req.into_writer();
    stream.write_all(&buffer)?;
    stream.flush()
}

pub fn serve(
    source: Source,
    assets: Option<Assets>,
    address: SocketAddr,
    theme: Theme,
    reload: bool,
    files: &[String],
    browser: Option<&str>,
) -> io::Result<()> {
    let server = Server::http(address).map_err(io::Error::other)?;
    let address = server.server_addr().to_ip().unwrap();
    let authority = address.to_string();
    let url = format!("http://{address}");
    for file in files {
        let path = format!("{url}/{}", encode(file));
        println!("{path}");
        if let Some(browser) = browser {
            if browser.is_empty() {
                open::that_detached(path)?;
            } else {
                open::with_detached(path, browser)?;
            }
        }
    }
    let preview = Preview {
        source,
        assets,
        theme,
        reload,
        pages: Mutex::default(),
        css: theme.css().as_bytes().into(),
        js: HIGHLIGHT.as_bytes().into(),
    };
    let localhost = format!("localhost:{}", address.port());
    let worker = || {
        for req in server.incoming_requests() {
            let allowed = req.headers().iter().any(|h| {
                h.field.equiv("Host")
                    && (h.value.as_str() == authority || h.value.as_str() == localhost)
            });
            let foreign = req
                .headers()
                .iter()
                .any(|h| h.field.equiv("Sec-Fetch-Site") && h.value.as_str() == "cross-site");
            let result = if allowed && !foreign {
                preview.get(&req)
            } else {
                Err(ErrorKind::PermissionDenied.into())
            };
            let response = result.unwrap_or_else(|e| match e.kind() {
                ErrorKind::NotFound => text(404, "Not found"),
                ErrorKind::PermissionDenied => text(403, "Access denied"),
                ErrorKind::InvalidData | ErrorKind::InvalidInput => {
                    text(400, "Invalid or oversized content")
                }
                _ => text(502, "Could not load content"),
            });
            let _ = send(req, response);
        }
    };
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(worker);
        }
        worker();
    });
    Ok(())
}
