//! Updating an installed copy from the project's GitHub releases.
//!
//! 1. Ask GitHub for the newest release (one request: version, notes, attached files) and compare
//!    its version with `[product] version` in the local `installer/infamous.toml`.
//! 2. Get the file list of the release's tag. GitHub gives every file's git blob hash, so comparing
//!    it with the hash of the local file (`sha1("blob <len>\0" + bytes)`) says exactly which files
//!    differ, without downloading them. Download only those (or one zip if many changed).
//! 3. Download the launcher and installer programs attached to the release when they changed, checked
//!    against the release's SHA256SUMS.txt.
//! 4. Everything is verified before anything on disk is touched. Then the files are moved into place
//!    and those the project no longer has are removed. `.installer/update.state` remembers the list.
//! 5. The game that worked so far is kept in `infamous-recomp/build-previous`, so an update can be undone.
//!
//! No extra crates: HTTP goes through `curl.exe` and zips through `tar.exe`, both part of
//! Windows 10/11 (and of every Linux/macOS). A private repository works with GITHUB_TOKEN set.

use crate::util::{self, Ctx, Error, Result};
use crate::{bail, hash, manifest::Manifest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// More changed files than this -> one zip download instead of one request per file.
const ZIP_THRESHOLD: usize = 150;

pub struct Remote {
    pub repo: String,
    pub branch: String,
    /// Folder inside the repository that holds the tree ("" = repository root).
    pub path: String,
    token: Option<String>,
}

impl Remote {
    pub fn new(m: &Manifest, repo: Option<&str>, branch: Option<&str>) -> Result<Remote> {
        let repo = repo
            .map(|r| r.to_string())
            .or_else(|| m.update_repo.clone())
            .ctx(|| "updating is not configured: installer/infamous.toml has no [update] repo (or pass --repo owner/name)")?;
        let repo = normalize_repo(&repo)?;
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());
        Ok(Remote {
            repo,
            branch: branch
                .map(|b| b.to_string())
                .unwrap_or_else(|| m.update_branch.clone()),
            path: m.update_path.clone(),
            token,
        })
    }
}

/// "owner/name", also accepting a pasted https://github.com/owner/name(.git) URL.
fn normalize_repo(r: &str) -> Result<String> {
    let mut s = r.trim().trim_end_matches('/').to_string();
    for p in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "git@github.com:",
    ] {
        if let Some(x) = s.strip_prefix(p) {
            s = x.to_string();
        }
    }
    let s = s.trim_end_matches(".git").to_string();
    let parts: Vec<&str> = s.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || !p
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
    {
        bail!("'{r}' is not a GitHub repository (expected owner/name)");
    }
    Ok(s)
}

// ---------------------------------------------------------------------------------------------
// HTTP (curl)
// ---------------------------------------------------------------------------------------------

fn curl_cmd(remote: &Remote, url: &str, accept: Option<&str>, trusted_redirect: bool) -> Command {
    let prog = if cfg!(windows) {
        // The real curl.exe, never a PowerShell alias; it ships in System32 since Windows 10 1803.
        let sys = std::env::var("SystemRoot")
            .map(|r| PathBuf::from(r).join("System32").join("curl.exe"))
            .ok();
        match sys {
            Some(p) if p.is_file() => p,
            _ => PathBuf::from("curl.exe"),
        }
    } else {
        PathBuf::from("curl")
    };
    let mut c = Command::new(prog);
    c.args([
        "-fsSL",
        "--retry",
        "3",
        "--retry-delay",
        "2",
        "--connect-timeout",
        "20",
        "-A",
        "infamous-installer",
    ]);
    if let Some(a) = accept {
        c.arg("-H").arg(format!("Accept: {a}"));
    }
    if let Some(t) = &remote.token {
        c.arg("-H")
            .arg(format!("Authorization: Bearer {}", t.trim()));
        if trusted_redirect {
            c.arg("--location-trusted");
        }
    }
    c.arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window when started from the setup program
    }
    c.stdin(Stdio::null());
    c
}

fn http_err(url: &str, stderr: &[u8]) -> Error {
    let msg = String::from_utf8_lossy(stderr).trim().to_string();
    let hint = if msg.contains("404") {
        " (repository, branch or file not found -- a private repository needs GITHUB_TOKEN)"
    } else if msg.contains("403") || msg.contains("429") {
        " (GitHub refused or rate-limited the request; try again later)"
    } else {
        ""
    };
    Error(format!(
        "download failed: {url}: {}{hint}",
        if msg.is_empty() {
            "no response".into()
        } else {
            msg
        }
    ))
}

fn get_bytes(remote: &Remote, url: &str, accept: Option<&str>) -> Result<Vec<u8>> {
    let out = curl_cmd(remote, url, accept, false)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ctx(|| "could not run curl (it is part of Windows 10 and 11)")?;
    if !out.status.success() {
        return Err(http_err(url, &out.stderr));
    }
    Ok(out.stdout)
}

fn get_file(remote: &Remote, url: &str, dest: &Path, trusted_redirect: bool) -> Result<()> {
    util::ensure_parent(dest)?;
    let out = curl_cmd(remote, url, None, trusted_redirect)
        .arg("-o")
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ctx(|| "could not run curl (it is part of Windows 10 and 11)")?;
    if !out.status.success() {
        return Err(http_err(url, &out.stderr));
    }
    Ok(())
}

/// One file of another public repository at a fixed commit (add-ons). `tell` gets the bytes so far.
pub fn get_pinned(
    repo: &str,
    commit: &str,
    path: &str,
    dest: &Path,
    tell: &mut dyn FnMut(u64),
) -> Result<()> {
    let remote = Remote {
        repo: repo.into(),
        branch: commit.into(),
        path: String::new(),
        token: None, // for the port's own repository only
    };
    let url = format!("{}/{repo}/{commit}/{}", raw_base(), url_path(path));
    util::ensure_parent(dest)?;
    let mut ch = curl_cmd(&remote, &url, None, false)
        .arg("-o")
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ctx(|| "could not run curl (it is part of Windows 10 and 11)")?;
    while ch.try_wait()?.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(200));
        tell(fs::metadata(dest).map(|m| m.len()).unwrap_or(0));
    }
    let out = ch.wait_with_output()?;
    if !out.status.success() {
        return Err(http_err(&url, &out.stderr));
    }
    Ok(())
}

/// API / raw-file hosts; INFAMOUS_UPDATE_API / INFAMOUS_UPDATE_RAW override them (testing, mirrors).
fn api_base() -> String {
    std::env::var("INFAMOUS_UPDATE_API")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into())
        .trim_end_matches('/')
        .to_string()
}
fn raw_base() -> String {
    std::env::var("INFAMOUS_UPDATE_RAW")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://raw.githubusercontent.com".into())
        .trim_end_matches('/')
        .to_string()
}

/// Percent-encode a repository path for a URL (keeps '/').
fn url_path(p: &str) -> String {
    let mut s = String::new();
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Minimal JSON (GitHub's tree listing)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(a, _)| a == k).map(|(_, b)| b),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
}

pub fn parse_json(src: &[u8]) -> Result<Json> {
    let mut p = Parser { s: src, i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        bail!("bad JSON: trailing data at byte {}", p.i);
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T> {
        Err(Error(format!("bad JSON: {what} at byte {}", self.i)))
    }
    fn lit(&mut self, w: &str, v: Json) -> Result<Json> {
        if self.s[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            self.err("unexpected word")
        }
    }
    fn value(&mut self) -> Result<Json> {
        self.ws();
        let Some(&c) = self.s.get(self.i) else {
            return self.err("unexpected end");
        };
        match c {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(v));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return self.err("expected a key");
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return self.err("expected ':'");
                    }
                    self.i += 1;
                    let x = self.value()?;
                    v.push((k, x));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(v));
                        }
                        _ => return self.err("expected ',' or '}'"),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Arr(v));
                }
                loop {
                    v.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Arr(v));
                        }
                        _ => return self.err("expected ',' or ']'"),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'n' => self.lit("null", Json::Null),
            _ => {
                let st = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
                match t.parse::<f64>() {
                    Ok(n) if !t.is_empty() => Ok(Json::Num(n)),
                    _ => self.err("unexpected character"),
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u32> {
        let Some(h) = self.s.get(self.i..self.i + 4) else {
            return self.err("short \\u escape");
        };
        let v = u32::from_str_radix(std::str::from_utf8(h).unwrap_or("x"), 16)
            .map_err(|_| Error(format!("bad JSON: bad \\u escape at byte {}", self.i)))?;
        self.i += 4;
        Ok(v)
    }
    fn string(&mut self) -> Result<String> {
        self.i += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.s.get(self.i) else {
                return self.err("unterminated string");
            };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.s.get(self.i) else {
                        return self.err("bad escape");
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp)
                                && self.s.get(self.i..self.i + 2) == Some(b"\\u")
                            {
                                self.i += 2;
                                let lo = self.hex4()?;
                                cp = 0x10000
                                    + ((cp - 0xD800) << 10)
                                    + (lo.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                            let mut b = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                        }
                        _ => return self.err("bad escape"),
                    }
                }
                _ => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| Error("bad JSON: invalid UTF-8 in a string".into()))
    }
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Release {
    pub tag: String,
    /// The tag without its leading "v".
    pub version: String,
    pub title: String,
    pub notes: String,
    /// "2026-12-24"
    pub date: String,
    pub assets: Vec<Asset>,
}

/// "v1.2.3" / "1.2" -> (1, 2, 3); anything after the numbers ("-beta") is ignored.
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+', ' ']).next()?;
    let mut n = [0u32; 3];
    let parts: Vec<&str> = v.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    for (i, p) in parts.iter().enumerate() {
        n[i] = p.parse().ok()?;
    }
    Some((n[0], n[1], n[2]))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn parse_release(j: &Json) -> Result<Release> {
    let text = |k: &str| j.get(k).and_then(Json::str).unwrap_or("").to_string();
    let tag = text("tag_name");
    if tag.is_empty() {
        bail!("unexpected answer from GitHub (a release without a tag)");
    }
    let mut assets = Vec::new();
    if let Some(Json::Arr(a)) = j.get("assets") {
        for x in a {
            let get = |k: &str| x.get(k).and_then(Json::str).unwrap_or("").to_string();
            assets.push(Asset {
                name: get("name"),
                url: get("browser_download_url"),
                size: match x.get("size") {
                    Some(Json::Num(n)) => *n as u64,
                    _ => 0,
                },
            });
        }
    }
    let title = text("name");
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        title: if title.is_empty() { tag.clone() } else { title },
        notes: text("body").replace("\r\n", "\n"),
        date: text("published_at").chars().take(10).collect(),
        tag,
        assets,
    })
}

/// The newest published release (drafts and pre-releases don't count); `None` if there is none yet.
pub fn latest_release(r: &Remote) -> Result<Option<Release>> {
    let url = format!("{}/repos/{}/releases/latest", api_base(), r.repo);
    match get_bytes(r, &url, Some("application/vnd.github+json")) {
        Ok(d) => Ok(Some(parse_release(&parse_json(&d)?)?)),
        Err(e) if e.0.contains("404") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Names of the programs a release carries, and where they go in an installation.
pub fn programs(m: &Manifest) -> Vec<(String, String)> {
    vec![
        (
            "infamous-installer.exe".into(),
            "installer/infamous-installer.exe".into(),
        ),
        (format!("{}.exe", m.product), format!("{}.exe", m.product)),
    ]
}

pub const SUMS: &str = "SHA256SUMS.txt";

/// `<sha256>  <name>` lines (sha256sum's format; a `*` before the name means binary mode).
pub fn parse_sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (h, n) = l.trim().split_once(char::is_whitespace)?;
            let ok = h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
            ok.then(|| {
                (
                    n.trim().trim_start_matches('*').to_string(),
                    h.to_ascii_lowercase(),
                )
            })
        })
        .collect()
}

/// Attached files are only taken from the project owner's own releases on GitHub (the owner, not the
/// exact repository, so that renaming the repository does not strand installed copies).
fn check_asset_url(r: &Remote, url: &str) -> Result<()> {
    let own = format!(
        "https://github.com/{}/",
        r.repo.split('/').next().unwrap_or("")
    );
    let testing = std::env::var("INFAMOUS_UPDATE_API")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    let l = url.to_ascii_lowercase();
    if (l.starts_with(&own.to_ascii_lowercase()) && l.contains("/releases/download/"))
        || (testing && l.starts_with("http://127.0.0.1"))
    {
        return Ok(());
    }
    bail!("the release points to a file outside {own} ({url}); not downloading it")
}

/// Download the release's launcher and installer if they differ from the installed ones. Returns
/// (verified download, destination) pairs; nothing in the installation is changed yet.
pub fn fetch_programs(
    root: &Path,
    m: &Manifest,
    r: &Remote,
    rel: &Release,
    log: &mut dyn FnMut(String),
) -> Result<Vec<(PathBuf, PathBuf)>> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let find = |n: &str| rel.assets.iter().find(|a| a.name.eq_ignore_ascii_case(n));
    let sums = find(SUMS).ctx(|| {
        format!(
            "release {} has no {SUMS}, so its programs can't be checked; not updating",
            rel.tag
        )
    })?;
    check_asset_url(r, &sums.url)?;
    let sums = parse_sums(&String::from_utf8_lossy(&get_bytes(r, &sums.url, None)?));
    let dir = root.join(".installer").join("update-programs");
    let _ = fs::remove_dir_all(&dir);
    let mut out = Vec::new();
    for (name, dest) in programs(m) {
        let (Some(a), Some(want)) = (find(&name), sums.get(&name)) else {
            bail!("release {} is incomplete: {name} is missing", rel.tag);
        };
        let dst = util::join_slash(root, &dest);
        if hash::sha256_file(&dst).map(|h| &h == want).unwrap_or(false) {
            continue;
        }
        check_asset_url(r, &a.url)?;
        log(format!(
            "Downloading {name} ({})",
            util::human_bytes(a.size)
        ));
        let p = dir.join(&name);
        get_file(r, &a.url, &p, false)?;
        if &hash::sha256_file(&p)? != want {
            bail!("{name} arrived damaged (its checksum does not match the release); run the update again");
        }
        out.push((p, dst));
    }
    Ok(out)
}

/// How much work an update is, told to the player before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    /// Only the launcher, the installer or documents changed.
    Moments,
    /// Some of the port's own code changed: those parts are compiled again.
    Minutes,
    /// The game code itself is made again from the player's files and compiled.
    Long,
}

impl Effort {
    pub fn text(self) -> &'static str {
        match self {
            Effort::Moments => "Quick: nothing has to be compiled.",
            Effort::Minutes => {
                "Some parts of the game are compiled again. This usually takes minutes, not an hour."
            }
            Effort::Long => {
                "The game code is made again from your files, about as long as the first installation."
            }
        }
    }
}

pub fn effort(plan: &Plan) -> Effort {
    let paths = || {
        plan.fetch
            .iter()
            .map(|e| e.path.as_str())
            .chain(plan.delete.iter().map(String::as_str))
    };
    let long = |p: &str| {
        p == "installer/generated.lock"
            || p.starts_with("installer/base-patches/")
            || p == "installer/hand.patch"
            || p.starts_with("installer/versions/")
            || p.starts_with("installer/pgo/")
    };
    let source = |p: &str| {
        let ext = p.rsplit('.').next().unwrap_or("");
        ["c", "cpp", "cc", "h", "hpp", "inl", "hlsl", "cmake", "lib"].contains(&ext)
            || p.ends_with("CMakeLists.txt")
            || p.starts_with("infamous-recomp/tools/region/")
    };
    if paths().any(long) {
        Effort::Long
    } else if paths().any(source) {
        Effort::Minutes
    } else {
        Effort::Moments
    }
}

/// A git working copy is somebody's development folder: an update would overwrite their edits.
pub fn is_dev_checkout(root: &Path) -> bool {
    root.join(".git").exists()
}

// ---------------------------------------------------------------------------------------------
// The version that is playable now, and the one before it
// ---------------------------------------------------------------------------------------------

fn built_path(root: &Path) -> PathBuf {
    root.join(".installer").join("built-version")
}

/// The version the installed game was built from. While an update is unfinished this is older than
/// `[product] version`, because the files are already new but the game is not.
pub fn built_version(root: &Path) -> Option<String> {
    let v = fs::read_to_string(built_path(root)).ok()?;
    Some(v.trim().to_string()).filter(|v| !v.is_empty())
}

pub fn set_built_version(root: &Path, v: &str) -> Result<()> {
    util::write_file(&built_path(root), v.as_bytes())
}

pub fn pending_path(root: &Path) -> PathBuf {
    root.join(".installer").join("update.pending")
}

/// Folder beside the build folder that holds the game before the last update.
const KEPT_DIR: &str = "build-previous";

/// How to start it (launch.txt) and its version.
fn previous_dir(root: &Path) -> PathBuf {
    root.join(".installer").join("previous")
}

fn launch_path(root: &Path) -> PathBuf {
    root.join("installer").join("launch.txt")
}

fn launch_exe(root: &Path, txt: &str) -> Option<PathBuf> {
    let v = txt.lines().find_map(|l| l.strip_prefix("exe="))?.trim();
    let p = PathBuf::from(v);
    Some(if p.is_absolute() {
        p
    } else {
        util::join_slash(root, v)
    })
}

/// Keep a copy of the game that works now, before an update builds a new one.
pub fn keep_previous(root: &Path, version: &str) -> Result<bool> {
    let Ok(txt) = fs::read_to_string(launch_path(root)) else {
        return Ok(false);
    };
    let dir = previous_dir(root);
    let Some(exe) = launch_exe(root, &txt).filter(|e| e.is_file()) else {
        return Ok(false);
    };
    let (name, build) = exe
        .file_name()
        .zip(exe.parent())
        .ctx(|| "the game has no file name")?;
    if build.file_name().is_some_and(|n| n == KEPT_DIR) {
        return Ok(true); // the player went back to the previous version: it is already kept
    }
    // Next to the build folder: the game looks for its assets, SDL3, DLSS and FSR relative to itself.
    let kept = build.with_file_name(KEPT_DIR).join(name);
    let part = kept.with_extension("part");
    util::copy_file(&exe, &part).ctx(|| "keeping a copy of the current game")?;
    let _ = fs::remove_dir_all(&dir); // no undo while the copy is being exchanged
    fs::rename(&part, &kept).ctx(|| "keeping a copy of the current game")?;
    let kept = util::rel_slash(&util::absolute(root), &util::absolute(&kept))
        .unwrap_or_else(|| util::path_str(&kept));
    let lines: Vec<String> = txt
        .lines()
        .map(|l| {
            if l.starts_with("exe=") {
                format!("exe={kept}")
            } else {
                l.to_string()
            }
        })
        .collect();
    let tmp = root.join(".installer").join("previous.new");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    fs::write(tmp.join("launch.txt"), lines.join("\n") + "\n")?;
    fs::write(tmp.join("version"), version)?;
    fs::rename(&tmp, &dir).ctx(|| "keeping a copy of the current game")?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Previous {
    pub version: String,
    /// The previous version is the one that starts now.
    pub active: bool,
}

pub fn previous(root: &Path) -> Option<Previous> {
    let d = previous_dir(root);
    let txt = fs::read_to_string(d.join("launch.txt")).ok()?;
    launch_exe(root, &txt).filter(|e| e.is_file())?;
    Some(Previous {
        version: fs::read_to_string(d.join("version"))
            .unwrap_or_default()
            .trim()
            .to_string(),
        active: d.join("launch.newer.txt").is_file(),
    })
}

/// Switch between the newest build and the one before it. Only `launch.txt` changes; saves and
/// settings are shared by both.
pub fn use_previous(root: &Path, on: bool) -> Result<()> {
    let d = previous_dir(root);
    let (newer, live) = (d.join("launch.newer.txt"), launch_path(root));
    match (on, newer.is_file()) {
        (true, false) => {
            if previous(root).is_none() {
                bail!("there is no previous version to go back to");
            }
            fs::copy(&live, &newer).ctx(|| "remembering the newer version")?;
            fs::copy(d.join("launch.txt"), &live).ctx(|| "switching to the previous version")?;
        }
        (false, true) => {
            fs::copy(&newer, &live).ctx(|| "switching to the newer version")?;
            fs::remove_file(&newer)?;
        }
        _ => {}
    }
    Ok(())
}

/// A finished build is the one to start, whatever was chosen before.
pub fn forget_rollback(root: &Path) {
    let _ = fs::remove_file(previous_dir(root).join("launch.newer.txt"));
}

// ---------------------------------------------------------------------------------------------
// Plan
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Entry {
    /// Path relative to the install folder (forward slashes).
    pub path: String,
    /// Path inside the repository.
    pub repo_path: String,
    /// git blob hash (hex).
    pub sha: String,
    pub size: u64,
}

#[derive(Debug)]
pub struct Plan {
    pub commit: String,
    pub fetch: Vec<Entry>,
    pub delete: Vec<String>,
    /// Every file the repository has (local paths), for the state file.
    pub all: Vec<String>,
    pub previous_commit: Option<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.fetch.is_empty() && self.delete.is_empty()
    }
    pub fn download_bytes(&self) -> u64 {
        self.fetch.iter().map(|e| e.size).sum()
    }
}

/// `.installer/update.state`: the commit this folder was last updated to and the files it got.
struct UpdateState {
    commit: Option<String>,
    files: Vec<String>,
}

fn state_path(root: &Path) -> PathBuf {
    root.join(".installer").join("update.state")
}

impl UpdateState {
    fn load(root: &Path) -> UpdateState {
        let mut st = UpdateState {
            commit: None,
            files: Vec::new(),
        };
        if let Ok(t) = fs::read_to_string(state_path(root)) {
            for l in t.lines() {
                if let Some(c) = l.strip_prefix("commit ") {
                    st.commit = Some(c.trim().to_string());
                } else if let Some(f) = l.strip_prefix("file ") {
                    st.files.push(f.to_string());
                }
            }
        }
        st
    }
}

/// The setup program's record of the files it placed: merged into `update.state` so the next
/// update removes those the repository no longer has (an update never deletes anything else).
pub fn record_installed(root: &Path, files: &[String]) -> Result<()> {
    let st = UpdateState::load(root);
    let mut all = st.files;
    for f in files {
        if !all.contains(f) {
            all.push(f.clone());
        }
    }
    let commit = st.commit.unwrap_or_else(|| "setup".to_string());
    save_state(root, &commit, &all)
}

fn save_state(root: &Path, commit: &str, files: &[String]) -> Result<()> {
    let mut s = format!("# Written by `infamous-installer update`.\ncommit {commit}\n");
    for f in files {
        s.push_str(&format!("file {f}\n"));
    }
    util::write_file(&state_path(root), s.as_bytes())
}

fn blob_sha(data: &[u8]) -> String {
    let mut buf = format!("blob {}\0", data.len()).into_bytes();
    buf.extend_from_slice(data);
    hash::hex(&hash::sha1(&buf))
}

/// The git blob hash of a local file, or None if it does not exist / can't be read.
pub fn git_blob_sha(p: &Path) -> Option<String> {
    Some(blob_sha(&fs::read(p).ok()?))
}

fn crlf_to_lf(d: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len());
    let mut i = 0;
    while i < d.len() {
        if d[i] == b'\r' && d.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        o.push(d[i]);
        i += 1;
    }
    o
}

/// Does the local file already hold this blob? A repository with `text=auto` stores text files
/// with LF line ends, while a Windows copy may have CRLF; both count as the same file.
pub fn local_matches(p: &Path, sha: &str) -> bool {
    let Ok(d) = fs::read(p) else { return false };
    if blob_sha(&d) == sha {
        return true;
    }
    d.windows(2).any(|w| w == b"\r\n") && blob_sha(&crlf_to_lf(&d)) == sha
}

/// Windows batch/PowerShell scripts are written with CRLF (cmd.exe misreads labels in LF files).
fn wants_crlf(path: &str) -> bool {
    let l = path.to_ascii_lowercase();
    cfg!(windows) && (l.ends_with(".cmd") || l.ends_with(".bat") || l.ends_with(".ps1"))
}

fn lf_to_crlf(d: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len() + d.len() / 16);
    for (i, &c) in d.iter().enumerate() {
        if c == b'\n' && (i == 0 || d[i - 1] != b'\r') {
            o.push(b'\r');
        }
        o.push(c);
    }
    o
}

/// Files an update must never write or delete, whatever the repository contains.
fn protected(m: &Manifest, p: &str) -> bool {
    let l = p.to_ascii_lowercase();
    let top = l.split('/').next().unwrap_or("");
    if [".installer", ".git", ".github"].contains(&top) {
        return true;
    }
    if let Some(link) = &m.link_name {
        if top == link.to_ascii_lowercase() {
            return true;
        }
    }
    // The programs the setup places next to the tree; a release carries them as attached files.
    l == "installer/infamous-installer.exe"
        || l == "installer/infamous-installer"
        || l == format!("{}.exe", m.product.to_ascii_lowercase())
        || l == format!("{}.exe", m.game_title.to_ascii_lowercase())
        || l.starts_with("installer/bin/")
        || l.starts_with("installer/target/")
        || m.is_generated(p)
}

pub fn plan(root: &Path, m: &Manifest, r: &Remote) -> Result<Plan> {
    let api = format!("{}/repos/{}", api_base(), r.repo);
    let commit = get_bytes(
        r,
        &format!("{api}/commits/{}", url_path(&r.branch)),
        Some("application/vnd.github.sha"),
    )?;
    let commit = String::from_utf8_lossy(&commit).trim().to_string();
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!(
            "GitHub did not return a commit for {} branch {} (got '{}')",
            r.repo,
            r.branch,
            commit.chars().take(60).collect::<String>()
        );
    }
    let tree = get_bytes(
        r,
        &format!("{api}/git/trees/{commit}?recursive=1"),
        Some("application/vnd.github+json"),
    )?;
    let tree = parse_json(&tree)?;
    if matches!(tree.get("truncated"), Some(Json::Bool(true))) {
        bail!("the repository has too many files for GitHub's file list; updating needs a smaller tree");
    }
    let Some(Json::Arr(items)) = tree.get("tree") else {
        bail!("unexpected answer from GitHub (no file list)")
    };
    let prefix = if r.path.is_empty() {
        String::new()
    } else {
        format!("{}/", r.path)
    };

    let mut remote: BTreeMap<String, Entry> = BTreeMap::new();
    for it in items {
        if it.get("type").and_then(Json::str) != Some("blob")
            || it.get("mode").and_then(Json::str) == Some("120000")
        {
            continue; // folders, submodules, symlinks
        }
        let (Some(rp), Some(sha)) = (
            it.get("path").and_then(Json::str),
            it.get("sha").and_then(Json::str),
        ) else {
            continue;
        };
        let Some(local) = rp.strip_prefix(prefix.as_str()) else {
            continue;
        };
        if local.is_empty()
            || local.split('/').any(|c| c == ".." || c.is_empty())
            || protected(m, local)
        {
            continue;
        }
        let size = match it.get("size") {
            Some(Json::Num(n)) => *n as u64,
            _ => 0,
        };
        remote.insert(
            local.to_string(),
            Entry {
                path: local.to_string(),
                repo_path: rp.to_string(),
                sha: sha.to_ascii_lowercase(),
                size,
            },
        );
    }
    if remote.is_empty() {
        bail!(
            "{} (branch {}{}) has no files to install",
            r.repo,
            r.branch,
            if r.path.is_empty() {
                String::new()
            } else {
                format!(", folder {}", r.path)
            }
        );
    }
    if !remote.contains_key("installer/infamous.toml") {
        bail!(
            "{} does not look like this port's published tree (no installer/infamous.toml{}). Check [update] repo/path in installer/infamous.toml.",
            r.repo,
            if r.path.is_empty() { " at the repository root".to_string() } else { format!(" under {}", r.path) }
        );
    }

    let fetch: Vec<Entry> = remote
        .values()
        .filter(|e| !local_matches(&util::join_slash(root, &e.path), &e.sha))
        .cloned()
        .collect();
    let st = UpdateState::load(root);
    // Files an earlier update or the setup program placed that the repository no longer has,
    // plus the manifest's [update] obsolete list (leftovers of older setups, e.g. the 1.0 setup's
    // private mod files, which made the first update's build fail).
    let mut delete: Vec<String> = Vec::new();
    for f in st.files.iter().chain(m.update_obsolete.iter()) {
        if !remote.contains_key(f)
            && !protected(m, f)
            && util::join_slash(root, f).is_file()
            && !delete.contains(f)
        {
            delete.push(f.clone());
        }
    }
    Ok(Plan {
        commit,
        fetch,
        delete,
        all: remote.into_keys().collect(),
        previous_commit: st.commit,
    })
}

// ---------------------------------------------------------------------------------------------
// Apply
// ---------------------------------------------------------------------------------------------

fn check_blob(p: &Path, e: &Entry) -> Result<()> {
    match git_blob_sha(p) {
        Some(h) if h == e.sha => Ok(()),
        Some(_) => bail!(
            "{} arrived damaged or changed on GitHub during the update; run the update again",
            e.path
        ),
        None => bail!("{} was not downloaded", e.path),
    }
}

fn find_zip_top(dir: &Path) -> Result<PathBuf> {
    let mut dirs = Vec::new();
    for d in fs::read_dir(dir).ctx(|| format!("reading {}", dir.display()))? {
        let d = d?;
        if d.file_type()?.is_dir() {
            dirs.push(d.path());
        }
    }
    if dirs.len() != 1 {
        bail!(
            "unexpected layout of the downloaded zip ({} top folders)",
            dirs.len()
        );
    }
    Ok(dirs.remove(0))
}

/// Clear the way for a new file. A running program (this installer, or the launcher) can't be
/// deleted on Windows but can be renamed; the old copy is cleaned up by the next update.
fn make_way(dst: &Path) -> Result<()> {
    util::ensure_parent(dst)?;
    if dst.exists() && fs::remove_file(dst).is_err() {
        let old = dst.with_extension("old");
        let _ = fs::remove_file(&old);
        fs::rename(dst, &old)
            .ctx(|| format!("replacing {} (is the game still running?)", dst.display()))?;
    }
    Ok(())
}

/// Download, verify and install the plan's files. `programs` are the already verified launcher and
/// installer (from, to). `log` gets one line per step.
pub fn apply(
    root: &Path,
    r: &Remote,
    plan: &Plan,
    programs: &[(PathBuf, PathBuf)],
    log: &mut dyn FnMut(String),
) -> Result<()> {
    let work = root.join(".installer").join("update");
    let _ = fs::remove_dir_all(&work);
    // Old copies of programs that were running during the previous update (X.old next to X.exe).
    for d in [root.to_path_buf(), root.join("installer")] {
        for f in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().map(|e| e == "old").unwrap_or(false)
                && p.with_extension("exe").is_file()
            {
                let _ = fs::remove_file(&p);
            }
        }
    }
    fs::create_dir_all(&work).ctx(|| format!("creating {}", work.display()))?;

    // 1. Everything downloaded and verified before the install folder is touched.
    let mut staged: Vec<(PathBuf, &Entry)> = Vec::new();
    if plan.fetch.len() > ZIP_THRESHOLD {
        let zip = work.join("update.zip");
        log(format!(
            "Downloading the whole update as one zip ({} files changed)",
            plan.fetch.len()
        ));
        get_file(
            r,
            &format!("{}/repos/{}/zipball/{}", api_base(), r.repo, plan.commit),
            &zip,
            true,
        )?;
        let x = work.join("x");
        fs::create_dir_all(&x)?;
        log("Unpacking".into());
        let tar = if cfg!(windows) {
            std::env::var("SystemRoot")
                .map(|s| PathBuf::from(s).join("System32").join("tar.exe"))
                .ok()
                .filter(|p| p.is_file())
                .unwrap_or_else(|| PathBuf::from("tar.exe"))
        } else {
            PathBuf::from("tar")
        };
        let mut c = if cfg!(windows) {
            let mut c = Command::new(tar); // bsdtar: reads zips
            c.arg("-xf").arg(&zip).arg("-C").arg(&x);
            c
        } else {
            let _ = tar;
            let mut c = Command::new("unzip"); // GNU tar can't read zips
            c.arg("-q").arg("-o").arg(&zip).arg("-d").arg(&x);
            c
        };
        c.stdin(Stdio::null()).stdout(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let out = c
            .stderr(Stdio::piped())
            .output()
            .ctx(|| "could not run tar (it is part of Windows 10 and 11)")?;
        if !out.status.success() {
            bail!(
                "unpacking the update failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        let top = find_zip_top(&x)?;
        for e in &plan.fetch {
            let p = util::join_slash(&top, &e.repo_path);
            check_blob(&p, e)?;
            staged.push((p, e));
        }
    } else {
        let n = plan.fetch.len();
        for (i, e) in plan.fetch.iter().enumerate() {
            log(format!("[{}/{n}] {}", i + 1, e.path));
            let p = work.join("f").join(format!("{i}"));
            get_file(
                r,
                &format!(
                    "{}/{}/{}/{}",
                    raw_base(),
                    r.repo,
                    plan.commit,
                    url_path(&e.repo_path)
                ),
                &p,
                false,
            )?;
            check_blob(&p, e)?;
            staged.push((p, e));
        }
    }

    // 2. Into place.
    for (src, e) in &staged {
        let dst = util::join_slash(root, &e.path);
        make_way(&dst)?;
        if wants_crlf(&e.path) {
            let d = fs::read(src)?;
            fs::write(&dst, lf_to_crlf(&d)).ctx(|| format!("writing {}", dst.display()))?;
        } else if fs::rename(src, &dst).is_err() {
            fs::copy(src, &dst).ctx(|| format!("writing {}", dst.display()))?;
        }
    }
    for (src, dst) in programs {
        make_way(dst)?;
        fs::copy(src, dst).ctx(|| format!("writing {}", dst.display()))?;
        log(format!("updated {}", dst.display()));
    }
    for f in &plan.delete {
        let p = util::join_slash(root, f);
        match fs::remove_file(&p) {
            Ok(()) => log(format!("removed {f}")),
            Err(e) => log(format!("could not remove {f}: {e}")),
        }
    }
    save_state(root, &plan.commit, &plan.all)?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// Which of the plan's files are worth naming in a summary.
pub fn summary(plan: &Plan) -> String {
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &plan.fetch {
        *groups
            .entry(e.path.split('/').next().unwrap_or(""))
            .or_default() += 1;
    }
    let mut parts: Vec<String> = groups.iter().map(|(g, n)| format!("{g} {n}")).collect();
    if !plan.delete.is_empty() {
        parts.push(format!("{} removed", plan.delete.len()));
    }
    parts.join(", ")
}

/// Distinct top-level folders touched (for deciding what needs rebuilding).
pub fn touched(plan: &Plan) -> BTreeSet<String> {
    plan.fetch
        .iter()
        .map(|e| e.path.clone())
        .chain(plan.delete.iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert_eq!(parse_version("nightly"), None);
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.0", "1.0.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn release_and_sums() {
        let j = parse_json(br#"{"tag_name":"v1.1.0","name":"","body":"a\r\nb","published_at":"2026-12-24T10:00:00Z","assets":[{"name":"Restrike.exe","size":5,"browser_download_url":"https://x"}]}"#).unwrap();
        let r = parse_release(&j).unwrap();
        assert_eq!(
            (r.version.as_str(), r.title.as_str(), r.date.as_str()),
            ("1.1.0", "v1.1.0", "2026-12-24")
        );
        assert_eq!(r.notes, "a\nb");
        assert_eq!(r.assets[0].size, 5);
        assert!(parse_release(&parse_json(b"{}").unwrap()).is_err());
        let h = "A".repeat(64);
        let s = parse_sums(&format!("{h} *Restrike.exe\n{h}  a b.txt\nshort x\n"));
        assert_eq!(s.len(), 2);
        assert_eq!(s["Restrike.exe"], "a".repeat(64));
        assert!(s.contains_key("a b.txt"));
    }

    #[test]
    fn downloads_only_from_the_project() {
        let r = Remote {
            repo: "me/port".into(),
            branch: "main".into(),
            path: String::new(),
            token: None,
        };
        assert!(
            check_asset_url(&r, "https://github.com/me/port/releases/download/v1/x.exe").is_ok()
        );
        assert!(
            check_asset_url(&r, "https://github.com/you/port/releases/download/v1/x.exe").is_err()
        );
        assert!(check_asset_url(&r, "https://evil.example/x.exe").is_err());
    }

    #[test]
    fn update_effort() {
        let plan = |files: &[&str]| Plan {
            commit: String::new(),
            fetch: files
                .iter()
                .map(|f| Entry {
                    path: f.to_string(),
                    repo_path: f.to_string(),
                    sha: String::new(),
                    size: 0,
                })
                .collect(),
            delete: vec![],
            all: vec![],
            previous_commit: None,
        };
        assert_eq!(effort(&plan(&["README.md"])), Effort::Moments);
        assert_eq!(
            effort(&plan(&["README.md", "ps3recomp/libs/a.c"])),
            Effort::Minutes
        );
        assert_eq!(
            effort(&plan(&["a.c", "installer/generated.lock"])),
            Effort::Long
        );
        assert_eq!(
            effort(&plan(&["installer/versions/NPUA80480/hand.patch"])),
            Effort::Long
        );
        assert_eq!(
            effort(&plan(&["infamous-recomp/tools/region/NPUA80480.txt"])),
            Effort::Minutes
        );
    }

    #[test]
    fn going_back_and_forward() {
        let root = std::env::temp_dir().join(format!("restrike-prev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("installer")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        let live = root.join("installer").join("launch.txt");
        let exe = root.join("build").join("game.exe");
        fs::write(&live, "exe=build/game.exe\ncwd=port\nenv=A=1\n").unwrap();
        fs::write(&exe, "one").unwrap();
        assert!(previous(&root).is_none());
        assert!(use_previous(&root, true).is_err());
        assert!(keep_previous(&root, "1.0.0").unwrap());
        // the update builds a new game and writes new launch settings
        fs::write(&exe, "two").unwrap();
        fs::write(&live, "exe=build/game.exe\ncwd=port\nenv=A=2\n").unwrap();
        let started = |root: &Path| {
            let t = fs::read_to_string(launch_path(root)).unwrap();
            (
                fs::read_to_string(launch_exe(root, &t).unwrap()).unwrap(),
                t.contains("A=1"),
            )
        };
        assert_eq!(started(&root), ("two".into(), false));
        use_previous(&root, true).unwrap();
        assert_eq!(started(&root), ("one".into(), true));
        assert_eq!(
            previous(&root),
            Some(Previous {
                version: "1.0.0".into(),
                active: true
            })
        );
        // beside the build folder, or the game would not find its assets and SDL3
        assert!(root.join("build-previous").join("game.exe").is_file());
        // updating again while on the old version keeps that same old version
        assert!(keep_previous(&root, "1.1.0").unwrap());
        assert_eq!(previous(&root).unwrap().version, "1.0.0");
        use_previous(&root, false).unwrap();
        assert_eq!(started(&root), ("two".into(), false));
        assert!(!previous(&root).unwrap().active);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn json_tree() {
        let j = parse_json(br#"{"sha":"ab","tree":[{"path":"a b/\u00e9.txt","mode":"100644","type":"blob","sha":"x","size":12},{"path":"d","type":"tree"}],"truncated":false}"#).unwrap();
        let Some(Json::Arr(t)) = j.get("tree") else {
            panic!()
        };
        assert_eq!(t[0].get("path").and_then(Json::str), Some("a b/\u{e9}.txt"));
        assert!(matches!(t[0].get("size"), Some(Json::Num(n)) if *n == 12.0));
        assert!(matches!(j.get("truncated"), Some(Json::Bool(false))));
    }

    #[test]
    fn blob_hash_matches_git() {
        // `printf 'hello\n' | git hash-object --stdin` = ce013625030ba8dba906f756967f9e9ca394464a
        let d = std::env::temp_dir().join("ifupd_blob_test.txt");
        fs::write(&d, b"hello\n").unwrap();
        assert_eq!(
            git_blob_sha(&d).as_deref(),
            Some("ce013625030ba8dba906f756967f9e9ca394464a")
        );
        let _ = fs::remove_file(&d);
    }

    #[test]
    fn line_ends() {
        let d = std::env::temp_dir().join("ifupd_eol_test.txt");
        fs::write(&d, b"hello\r\n").unwrap();
        assert!(local_matches(
            &d,
            "ce013625030ba8dba906f756967f9e9ca394464a"
        )); // blob of "hello\n"
        assert!(!local_matches(
            &d,
            "0000000000000000000000000000000000000000"
        ));
        let _ = fs::remove_file(&d);
        assert_eq!(lf_to_crlf(b"a\nb\r\nc\n"), b"a\r\nb\r\nc\r\n");
        assert_eq!(crlf_to_lf(b"a\r\nb\rc"), b"a\nb\rc");
    }

    #[test]
    fn repo_names() {
        assert_eq!(
            normalize_repo("https://github.com/whompay/inFAMOUSreborn").unwrap(),
            "whompay/inFAMOUSreborn"
        );
        assert_eq!(
            normalize_repo("whompay/inFAMOUSreborn.git").unwrap(),
            "whompay/inFAMOUSreborn"
        );
        assert!(normalize_repo("nope").is_err());
        assert_eq!(url_path("a b/c+d.txt"), "a%20b/c%2Bd.txt");
    }
}

#[cfg(test)]
mod manifest_tests {
    fn shipped_manifest() -> crate::manifest::Manifest {
        crate::manifest::Manifest::load(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/infamous.toml"
        )))
        .unwrap()
    }

    #[test]
    fn shipped_manifest_has_update_section() {
        let m = shipped_manifest();
        assert_eq!(m.update_repo.as_deref(), Some("daichiro07-png/Restrike"));
        assert_eq!(m.update_branch, "main");
        assert_eq!(m.update_path, "");
        assert_eq!(m.product, "Restrike");
        assert!(crate::update::parse_version(&m.version).is_some());
    }

    #[test]
    fn shipped_spu_lift_overwrites_patched_outputs() {
        let m = shipped_manifest();
        let step = m.steps.iter().find(|s| s.id == "spu-lift").unwrap();
        assert!(
            step.run.iter().any(|arg| arg == "--relift"),
            "spu-lift must overwrite previously patched sources during --regen/update"
        );
    }

    #[test]
    fn shipped_player_build_uses_pgo_with_shipped_profile() {
        // PGO=USE is safe on any clang-cl: infamous-recomp/CMakeLists.txt probes the profile
        // with the real compiler and falls back to a plain build if it can't read it.
        let m = shipped_manifest();
        assert!(m.build_configure.iter().any(|arg| arg == "-DPORT_PGO=USE"));
        assert!(m
            .build_configure
            .iter()
            .any(|arg| arg.starts_with("-DPORT_PGO_PROFILE=")
                && arg.ends_with("pgo/performance-r18.profdata")));
        assert!(
            crate::util::any_match(&m.export_keep, "installer/pgo/performance-r18.profdata"),
            "PGO profile must be published"
        );
    }
}

#[cfg(test)]
mod v246_tests {
    use super::*;

    #[test]
    fn setup_file_list_is_merged_into_the_update_state() {
        let d = std::env::temp_dir().join(format!("upd-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        // fresh install: the setup's list becomes the baseline
        record_installed(&d, &["a/x.c".to_string(), "b.txt".to_string()]).unwrap();
        let st = UpdateState::load(&d);
        assert_eq!(st.commit.as_deref(), Some("setup"));
        assert_eq!(st.files, vec!["a/x.c", "b.txt"]);
        // an update recorded its commit; re-running setup keeps it and adds new names once
        save_state(
            &d,
            "0123456789abcdef0123456789abcdef01234567",
            &["b.txt".to_string()],
        )
        .unwrap();
        record_installed(&d, &["b.txt".to_string(), "c/skate.cpp".to_string()]).unwrap();
        let st = UpdateState::load(&d);
        assert_eq!(
            st.commit.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(st.files, vec!["b.txt", "c/skate.cpp"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn shipped_manifest_forbids_the_private_mod_and_lists_its_leftovers() {
        let m = crate::manifest::Manifest::load(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/infamous.toml"
        )))
        .unwrap();
        for f in [
            "infamous-recomp/skate_mod.cpp",
            "infamous-recomp/skate_passthrough.h",
            "infamous-recomp/mods/skate/README.md",
            "ps3recomp/libs/video/rsx_skate_actor.c",
            "ps3recomp/libs/video/rsx_skate_actor.h",
            "infamous-recomp/tools/bench/skate_drive.ps1",
            "infamous-recomp/HANDOFF_v246.md",
            "infamous-recomp/handoff_private.txt",
            "infamous-recomp/AGENT_NOTES.rst",
            "infamous-recomp/coord_session.md",
            "infamous-recomp/thread_perf_notes.txt",
            "INFAMOUS_CODE_PROVENANCE_AUDIT.md",
            "infamous-recomp/gamedata-test/dev_hdd0/home/00000001/savedata/BLES00000_INFAMOUS_0/STATE",
        ] {
            assert_eq!(crate::pipeline::forbidden(&m, &[f.to_string()]).len(), 1, "{f} must be forbidden");
            assert!(crate::util::any_match(&m.export_exclude, f), "{f} must be excluded");
            assert!(!crate::util::any_match(&m.export_keep, f), "{f} must not be kept");
        }
        for f in [
            "infamous-recomp/trainer.cpp",
            "ps3recomp/libs/video/rsx_d3d12_abi.h",
            "infamous-recomp/CMakeLists.txt",
            "ps3recomp/CMakeLists.txt",
            "infamous-recomp/stubs.cpp",
        ] {
            assert!(
                crate::pipeline::forbidden(&m, &[f.to_string()]).is_empty(),
                "{f} is needed"
            );
            assert!(
                !crate::util::any_match(&m.export_exclude, f)
                    || crate::util::any_match(&m.export_keep, f),
                "{f} must be exported"
            );
        }
        for f in [
            "infamous-recomp/settings.ini",
            "infamous-recomp/play_pgo.cmd",
            "infamous-recomp/_bgtest/A_textures_off.cmd",
            "infamous-recomp/memcmd.txt.out",
            "infamous-recomp/tools/v246A_build.cmd",
        ] {
            assert!(
                crate::util::any_match(&m.export_exclude, f)
                    && !crate::util::any_match(&m.export_keep, f),
                "{f} must be excluded"
            );
        }
        assert!(
            !crate::util::any_match(&m.export_exclude, "infamous-recomp/build.cmd")
                || crate::util::any_match(&m.export_keep, "infamous-recomp/build.cmd")
        );
        assert!(m
            .update_obsolete
            .iter()
            .any(|f| f == "ps3recomp/libs/video/rsx_skate_actor.c"));
        assert!(m
            .update_obsolete
            .iter()
            .all(|f| crate::pipeline::forbidden(&m, &[f.clone()]).len() == 1));
    }
}
