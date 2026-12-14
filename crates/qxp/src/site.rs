//! Serving a node's published site (a plain directory of files) to peers.

use std::path::{Path, PathBuf};

use crate::e2e::MAX_BODY;

/// A response to a site request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub status: u16,
    pub ctype: String,
    pub body: Vec<u8>,
}

impl Page {
    pub fn text(status: u16, msg: &str) -> Page {
        Page {
            status,
            ctype: "text/plain; charset=utf-8".into(),
            body: msg.as_bytes().to_vec(),
        }
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Map a request path to a file under `root`, refusing anything that could
/// escape it (`..`, backslashes, NUL, symlinks pointing outside).
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = percent_decode(path)?;
    let mut p = root.to_path_buf();
    for comp in path.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." || comp.contains('\\') || comp.contains('\0') || comp.starts_with('.') {
            return None;
        }
        p.push(comp);
    }
    if p.is_dir() {
        p.push("index.html");
    }
    let real = p.canonicalize().ok()?;
    let root_real = root.canonicalize().ok()?;
    if !real.starts_with(&root_real) || !real.is_file() {
        return None;
    }
    Some(real)
}

pub fn content_type(p: &Path) -> &'static str {
    match p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Serve `path` from the site rooted at `root`.
pub fn serve(root: &Path, path: &str) -> Page {
    if !root.is_dir() {
        return Page::text(404, "This node has not published a site.");
    }
    let Some(file) = resolve(root, path) else {
        return Page::text(404, "Not found.");
    };
    match std::fs::metadata(&file) {
        Ok(m) if m.len() as usize > MAX_BODY => {
            return Page::text(413, "File too large for QXP v0 (limit 768 KiB).");
        }
        Err(_) => return Page::text(404, "Not found."),
        _ => {}
    }
    match std::fs::read(&file) {
        Ok(body) => Page {
            status: 200,
            ctype: content_type(&file).into(),
            body,
        },
        Err(_) => Page::text(500, "Read error."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_and_confines() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("site");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("index.html"), "<h1>home</h1>").unwrap();
        std::fs::write(root.join("sub/a b.txt"), "spaced").unwrap();
        std::fs::write(dir.path().join("secret"), "nope").unwrap();

        assert_eq!(serve(&root, "/").body, b"<h1>home</h1>");
        assert_eq!(serve(&root, "/index.html?x=1").status, 200);
        assert_eq!(serve(&root, "/sub/a%20b.txt").body, b"spaced");
        assert_eq!(serve(&root, "/../secret").status, 404);
        assert_eq!(serve(&root, "/sub/../../secret").status, 404);
        assert_eq!(serve(&root, "/%2e%2e/secret").status, 404);
        assert_eq!(serve(&root, "/missing").status, 404);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret"), root.join("link")).unwrap();
            assert_eq!(serve(&root, "/link").status, 404);
        }
    }
}
