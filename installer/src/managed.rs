//! Restrike inside RecompLauncher (recomplauncher.com). Its players get a zip instead of Setup: RecompLauncher unpacks
//! it, runs `Restrike.exe --prepare` once per release and starts the game with `Restrike.exe --play`.
//! `recomplauncher.json` tells it how; `manifest_json` writes that file, so its settings are always the launcher's own.
//!
//! Everything the game writes goes to one data folder, the player's copy of the game is only read, and updates are
//! RecompLauncher's job. An ordinary install has no `installer/release-files.txt` and is not affected by any of this.

use crate::launch::{self, Row};
use crate::manifest::Manifest;
use crate::setup::{self, Check, GameProblem, GameSource, Progress};
use crate::util::{self, Result};
use crate::{addons, game, hash, lock, pipeline, toolchain, update};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Only in the RecompLauncher download: `<sha256> <path>` of every file in it.
pub const FILES: &str = "installer/release-files.txt";
pub const JSON: &str = "recomplauncher.json";
const MANIFEST: &str = "installer/infamous.toml";
const DATA: &str = "recompdata";
/// In the data folder, written last: what the game there was built from.
const BUILT: &str = "restrike-build.txt";
/// `--play` could not start: the copy of the game is gone, or there is no finished build.
pub const NO_GAME: i32 = 20;
pub const NO_BUILD: i32 = 21;

/// This folder is a RecompLauncher install.
pub fn is(root: &Path) -> bool {
    util::join_slash(root, FILES).is_file()
}

/// Started by RecompLauncher, which shows messages itself.
pub fn in_launcher() -> bool {
    std::env::var("RECOMPLAUNCHER").is_ok_and(|v| v == "1")
}

/// Where the game keeps what it writes, if this is a RecompLauncher install.
pub fn data_dir(root: &Path) -> Option<PathBuf> {
    is(root).then(|| {
        std::env::var_os("RECOMPLAUNCHER_DATA")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(DATA))
    })
}

/// Where the unlocked program file goes: the player's own copy is never written to.
pub fn eboot_dir(root: &Path, title_id: &str) -> Option<PathBuf> {
    data_dir(root).map(|d| d.join("eboot").join(title_id))
}

/// Where the console's hard disk is for the game: it installs about 1.3 GB there on its first start.
pub fn hard_disk(data: &Path) -> (String, String) {
    let d = data.join("gamedata").join("dev_hdd0");
    ("PS3_HDD0_ROOT".into(), util::path_str(&d))
}

/// The game reads its list of effects from the folder it runs in.
pub fn fill_data_dir(port: &Path, data: &Path) -> Result<()> {
    std::fs::create_dir_all(data.join("logs"))?;
    let list = port.join("pso_list.txt");
    if list.is_file() {
        util::copy_file(&list, &data.join("pso_list.txt"))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// --prepare
// ---------------------------------------------------------------------------------------------

/// Why the setup step stops: a file the player picked (its input's id), or anything else.
enum Stop {
    Input(&'static str, String),
    Other(String),
}

impl From<String> for Stop {
    fn from(s: String) -> Stop {
        Stop::Other(s)
    }
}

impl From<util::Error> for Stop {
    fn from(e: util::Error) -> Stop {
        Stop::Other(e.0)
    }
}

#[derive(Default, Debug, PartialEq)]
struct Args {
    game: Option<PathBuf>,
    unlock: Option<PathBuf>,
    tools: bool,
    addons: Vec<String>,
}

/// Add-ons need the flag that says the player accepted that maker's license.
fn parse(args: &[String]) -> std::result::Result<Args, String> {
    let mut a = Args::default();
    let has = |f: &str| args.iter().any(|x| x == f);
    for x in args {
        let path = |k: &str| {
            x.strip_prefix(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if let Some(p) = path("--game=") {
            a.game = Some(p);
        } else if let Some(p) = path("--unlock=") {
            a.unlock = Some(p);
        } else if let Some((id, license)) = match x.as_str() {
            "--dlss" => Some(("dlss", "--accept-nvidia-license")),
            "--fsr" => Some(("fsr", "--accept-amd-license")),
            _ => None,
        } {
            if !has(license) {
                return Err(format!("{x} needs {license}."));
            }
            a.addons.push(id.into());
        }
    }
    a.tools = has("--accept-vs-license");
    a.addons.sort();
    Ok(a)
}

/// Lines for RecompLauncher. It may close the pipe; that must not stop a build.
fn say(line: &str) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", line.trim_end());
    let _ = o.flush();
}

struct Shown {
    fraction: f32,
    text: String,
    at: Instant,
}

/// `progress 0.42 What is happening`, never backwards and not more often than anyone can read.
fn progress(last: &Mutex<Option<Shown>>, fraction: f32, phase: &str, detail: &str) {
    let mut g = last.lock().unwrap();
    let text = if detail.is_empty() {
        phase.to_string()
    } else {
        format!("{phase}: {detail}")
    };
    let mut f = fraction.clamp(0.0, 1.0);
    if let Some(l) = &*g {
        f = f.max(l.fraction);
        let same_phase = l.text.split(": ").next() == text.split(": ").next();
        if l.text == text && f - l.fraction < 0.005
            || same_phase && l.at.elapsed() < Duration::from_millis(400)
        {
            return;
        }
    }
    say(&format!("progress {f:.3} {text}"));
    *g = Some(Shown {
        fraction: f,
        text,
        at: Instant::now(),
    });
}

/// `Restrike.exe --prepare`: everything between unpacking and playing, without a window or a question. Returns the exit code.
pub fn prepare(root: &Path, args: &[String]) -> i32 {
    match run(root, args) {
        Ok(()) => 0,
        Err(Stop::Input(id, why)) => {
            say(&format!("wrong-input {id} {}", why.replace('\n', " ")));
            1
        }
        Err(Stop::Other(why)) => {
            say(&why);
            1
        }
    }
}

fn run(root: &Path, args: &[String]) -> std::result::Result<(), Stop> {
    let a = parse(args)?;
    let data = data_dir(root).ok_or_else(|| {
        "--prepare is for the RecompLauncher download. Use Restrike-Setup.exe instead.".to_string()
    })?;
    let last = Mutex::new(None);
    let show = |f: f32, phase: &str, detail: &str| progress(&last, f, phase, detail);
    let log = |l: String| say(&l);
    show(0.0, "Checking your game", "");
    std::fs::create_dir_all(&data).map_err(util::Error::from)?;
    let _ = std::fs::create_dir_all(root.join("mods"));

    let m = Manifest::load(&root.join("installer").join("infamous.toml"))?;
    let link = root.join(m.link_name.as_deref().unwrap_or("game"));
    let files = release_files(root)?;
    let mark = data.join(BUILT);
    let before = std::fs::read_to_string(&mark).unwrap_or_default();

    // 1. The copy of the game: the one picked now, or the one from last time.
    let source = match &a.game {
        Some(p) if p.is_file() => Some(GameSource::Iso {
            path: p.clone(),
            key: None,
        }),
        Some(p) => Some(GameSource::Folder(p.clone())),
        None => None,
    };
    let (title_id, copy, bytes) = match &source {
        Some(src) => {
            let i = setup::check_game(src, &m.title_ids)
                .map_err(|e| Stop::Input("game", copy_problem(e)))?;
            (i.title_id, copy_id(src), i.copy_bytes)
        }
        None => {
            let g = game::locate(&link)
                .ok()
                .filter(|_| link.join("PS3_GAME").is_dir());
            let g = g.ok_or_else(|| {
                "Your copy of the game isn't where it was. Choose it again.".to_string()
            })?;
            let was = value(&before, "copy").unwrap_or_default().to_string();
            (g.title_id().to_string(), was, 0)
        }
    };

    // 2. Nothing to do? RecompLauncher runs this again after every update.
    let after = format!(
        "build={}\ngame={title_id}\ncopy={copy}\naddons={}\n",
        build_id(&files),
        a.addons.join(",")
    );
    if before == after && ready(root, &link) {
        update::set_built_version(root, &m.version)?;
        say("progress 1 Already built");
        return Ok(());
    }

    // 3. What would only fail after a long wait.
    let unlock = unlock(root, &title_id, source.as_ref(), &link, a.unlock.as_deref())?;
    let on_disk = |d: &Path| d.join(".copied-from-disc-image").is_file();
    let need = setup::space_needed(0, if on_disk(&link) { 0 } else { bytes });
    let built = m_exe(root).is_some();
    if let (Some(free), false) = (util::free_space(root), built) {
        if free < need {
            return Err(format!(
                "Not enough free space: {} are needed on this drive and {} are free.",
                util::human_bytes(need),
                util::human_bytes(free)
            )
            .into());
        }
    }
    if toolchain::bundled_python(root).is_none() {
        return Err("This download is incomplete (its python folder is missing). Reinstall Restrike in RecompLauncher.".to_string().into());
    }
    if !matches!(setup::check_build_tools(), Check::Ok(_)) {
        if !a.tools {
            return Err("Building the game needs Microsoft's Visual Studio Build Tools. Tick them in the setup, or install them yourself, then press Set Up again.".to_string().into());
        }
        show(
            0.01,
            "Installing Microsoft's C++ compiler",
            "a few GB; Windows may ask for permission",
        );
        setup::install_build_tools(&log)?;
    }

    // From here on the old build no longer counts as finished.
    let _ = std::fs::remove_file(&mark);
    for x in &m.addons {
        if !a.addons.contains(&x.id) && addons::ours(root, x) {
            addons::remove(root, x)?;
        }
    }
    keep_times(root, &files)?;

    // 4. The game's files: a disc image is unpacked, a folder is used where it is.
    let folder = match &source {
        Some(GameSource::Iso { path, .. }) => {
            show(0.03, "Copying the game from your disc image", "");
            // another version of the game would leave files of the first one behind
            if game::locate(&link).is_ok_and(|g| g.title_id() != title_id) && !inside(path, &link) {
                setup::forget_copied_disc(&link)?;
            }
            let copied =
                |f: f32, d: &str| show(0.03 + 0.22 * f, "Copying the game from your disc image", d);
            setup::copy_disc(path, None, &link, &copied, &|| false, &log)?;
            Some(link.clone())
        }
        Some(GameSource::Folder(p)) => {
            if !inside(p, &link) {
                setup::forget_copied_disc(&link)?;
            }
            Some(p.clone())
        }
        None => None,
    };

    // 5. Rebuild the game code and compile it.
    let cli = root.join("installer").join("infamous-installer.exe");
    let mut cmd = Command::new(cli);
    cmd.args(["install", "-y", "--keep-times", "--root"])
        .arg(root);
    if patches_changed(root, &m) {
        cmd.arg("--regen");
    }
    if let Some(f) = &folder {
        cmd.arg("--game").arg(f);
    }
    match &unlock {
        Some(Unlock::File(f)) => cmd.arg("--eboot").arg(f),
        Some(Unlock::Rpcs3(f)) => cmd.arg("--rpcs3").arg(f),
        None => &mut cmd,
    };
    for x in &a.addons {
        cmd.arg("--add").arg(x);
    }
    let p = Arc::new(Mutex::new(Progress::default()));
    let phase = Mutex::new(String::new());
    let set = |f: f32, ph: &str, d: &str| {
        let mut g = phase.lock().unwrap();
        if !ph.is_empty() {
            *g = ph.to_string();
        }
        show(f, &g, d);
    };
    setup::run_cli(cmd, root, &p, &Default::default(), &|| false, &set, &log).map_err(|e| {
        if e.contains("not one of the versions") {
            Stop::Input("game", "This copy was changed or updated. Restrike needs the game as first released, without an update.".into())
        } else if e.contains("RPCS3 finished but") {
            Stop::Input("unlock", "RPCS3 could not unlock your copy. Start the game in RPCS3 once, or choose a decrypted EBOOT.elf.".into())
        } else {
            Stop::Other(format!("{e}\nSetting up stopped here. Press Set Up again: it continues where it stopped. If it stops at the same place, please report it with the full log: https://github.com/{}/issues", m.update_repo.as_deref().unwrap_or("daichiro07-png/Restrike")))
        }
    })?;
    if !ready(root, &link) {
        return Err("The build finished, but the game isn't there."
            .to_string()
            .into());
    }
    util::write_file(&mark, after.as_bytes())?;
    say("progress 1 Ready to play");
    Ok(())
}

/// `p` is `dir` or something in it, links followed.
fn inside(p: &Path, dir: &Path) -> bool {
    match (p.canonicalize(), dir.canonicalize()) {
        (Ok(p), Ok(d)) => p.starts_with(d),
        _ => false,
    }
}

fn copy_problem(e: GameProblem) -> String {
    match e {
        GameProblem::Other(t) if t.contains("could not find PS3_GAME") => "There is no PS3 game in this folder. Choose the one that has PS3_GAME in it (USA PlayStation Store version: the NPUA80480 folder).".into(),
        GameProblem::NeedsKey => "This disc image is encrypted. Put its .dkey file next to it, with the same name, or choose a decrypted one.".into(),
        GameProblem::BadKey => "The .dkey file next to this disc image belongs to another disc.".into(),
        e => e.to_string(),
    }
}

/// The same copy picked again gives the same text.
fn copy_id(src: &GameSource) -> String {
    match src {
        GameSource::Iso { path, .. } => {
            let n = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            format!("{}|{n}", util::path_str(&util::absolute(path)))
        }
        GameSource::Folder(p) => util::path_str(&util::absolute(p)),
    }
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

fn m_exe(root: &Path) -> Option<PathBuf> {
    let l = launch::Launch::load(root).ok()?;
    (l.exe.is_file() && !pipeline::is_wiped(&l.exe)).then_some(l.exe)
}

fn ready(root: &Path, link: &Path) -> bool {
    m_exe(root).is_some() && link.join("PS3_GAME").join("PARAM.SFO").is_file()
}

/// Before `--play`: a reason and exit code if the game can't start.
pub fn problem(root: &Path) -> Option<(i32, &'static str)> {
    if m_exe(root).is_none() {
        return Some((NO_BUILD, "The game is not built yet."));
    }
    let m = Manifest::load(&root.join("installer").join("infamous.toml")).ok()?;
    let link = root.join(m.link_name.as_deref()?);
    (!ready(root, &link)).then_some((NO_GAME, "Your copy of the game isn't where it was."))
}

#[derive(Debug, PartialEq)]
enum Unlock {
    File(PathBuf),
    Rpcs3(PathBuf),
}

/// What turns a locked program file into one that can be read, if this copy needs that.
fn unlock(
    root: &Path,
    title_id: &str,
    source: Option<&GameSource>,
    link: &Path,
    picked: Option<&Path>,
) -> std::result::Result<Option<Unlock>, Stop> {
    use game::Kind;
    let elf = |p: &Path| matches!(game::classify(p), Ok(Kind::Elf));
    let done = eboot_dir(root, title_id).map(|d| d.join("EBOOT.elf"));
    let folder = |p: &Path| {
        game::locate(p).is_ok_and(|g| {
            elf(&g.eboot_elf())
                || matches!(
                    game::classify(&g.eboot_bin()),
                    Ok(Kind::Elf | Kind::DebugSelf)
                )
        })
    };
    let open = match source {
        Some(GameSource::Folder(p)) => folder(p),
        None => folder(link),
        Some(GameSource::Iso { path, .. }) => {
            let mut img = crate::iso::open_ready(path, None)?;
            let mut head = |n: &str| {
                let e = img.find(&format!("PS3_GAME/USRDIR/{n}"))?;
                Some(game::classify_head(&img.read_head(&e, 64).ok()?))
            };
            head("EBOOT.elf") == Some(Kind::Elf)
                || matches!(head("EBOOT.BIN"), Some(Kind::Elf | Kind::DebugSelf))
        }
    };
    if open || done.is_some_and(|d| elf(&d)) {
        return Ok(None);
    }
    match picked {
        Some(p) if elf(p) => Ok(Some(Unlock::File(p.to_path_buf()))),
        Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => {
            Ok(Some(Unlock::Rpcs3(p.to_path_buf())))
        }
        Some(_) => Err(Stop::Input(
            "unlock",
            "That file is not a decrypted EBOOT.elf. Choose one, or rpcs3.exe.".into(),
        )),
        None => match setup::find_rpcs3() {
            Some(p) => Ok(Some(Unlock::Rpcs3(p))),
            None => Err(Stop::Other(
                "Your copy of the game is still locked. Under Add-ons, choose rpcs3.exe (the RPCS3 emulator unlocks it) or your decrypted EBOOT.elf, then press Set Up again.".into(),
            )),
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Which files came with the release
// ---------------------------------------------------------------------------------------------

/// `<sha256> <path>` lines of what the download holds, sorted by path.
pub fn file_list(files: &[(String, PathBuf)]) -> Result<String> {
    let mut v: Vec<&(String, PathBuf)> = files.iter().collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    let mut t = String::new();
    for (rel, p) in v {
        let h = if rel == MANIFEST {
            // The version number alone does not make it another game.
            let text = std::fs::read_to_string(p)?;
            let rest: Vec<&str> = text
                .lines()
                .filter(|l| !l.starts_with("version = "))
                .collect();
            hash::sha256_hex(rest.join("\n").as_bytes())
        } else {
            hash::sha256_file(p)?
        };
        t.push_str(&format!("{h} {rel}\n"));
    }
    Ok(t)
}

fn release_files(root: &Path) -> Result<BTreeMap<String, String>> {
    let t = std::fs::read_to_string(util::join_slash(root, FILES))?;
    Ok(t.lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(h, p)| (p.to_string(), h.to_string()))
        .collect())
}

/// Files that end up in the game or decide how it is built; not the launcher, the texts or the pictures.
fn matters(path: &str) -> bool {
    !(path.ends_with(".md")
        || path.ends_with(".exe")
        || path.starts_with("docs/")
        || path.starts_with("installer/src/")
        || path.starts_with("installer/brand/")
        || path.starts_with("installer/Cargo."))
}

/// The same for two releases that build the same game.
fn build_id(files: &BTreeMap<String, String>) -> String {
    let mut t = String::new();
    for (p, h) in files.iter().filter(|(p, _)| matters(p)) {
        t.push_str(&format!("{h} {p}\n"));
    }
    hash::sha256_hex(t.as_bytes())
}

/// An update writes every file again. The compiler goes by the time of a file, so a file that is still the same gets
/// its old time back and one that changed gets the current time: only what changed is compiled.
fn keep_times(root: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    let list = root.join(".installer").join("release-times");
    let nanos = |t: SystemTime| {
        t.duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
    };
    let old: BTreeMap<String, (String, u64)> = std::fs::read_to_string(&list)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, ' ');
            let (h, t, p) = (it.next()?, it.next()?.parse().ok()?, it.next()?);
            Some((p.to_string(), (h.to_string(), t)))
        })
        .collect();
    let now = nanos(SystemTime::now());
    let mut t = String::new();
    for (p, h) in files.iter().filter(|(p, _)| matters(p)) {
        let when = match old.get(p) {
            Some((was, time)) if was == h => *time,
            _ => now,
        };
        let f = std::fs::OpenOptions::new()
            .write(true)
            .open(util::join_slash(root, p));
        if let Ok(f) = f {
            let _ = f.set_modified(UNIX_EPOCH + Duration::from_nanos(when));
        }
        t.push_str(&format!("{h} {when} {p}\n"));
    }
    util::write_file(&list, t.as_bytes())
}

/// The game code on disk was finished with an earlier release's patches.
fn patches_changed(root: &Path, m: &Manifest) -> bool {
    let st = lock::State::load(&root.join(".installer").join("state"));
    if !st.applied {
        return false;
    }
    let m = m.for_eboot(st.eboot.as_deref().unwrap_or_default());
    match m.load_lock(&root.join("installer")) {
        Ok(Some(l)) => !pipeline::lock_satisfied(root, &l).unwrap_or(false),
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// recomplauncher.json
// ---------------------------------------------------------------------------------------------

fn js(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Only shown after "Show Advanced Options".
const ADVANCED: &[&str] = &[
    "SHADOWS",
    "TEX_MIPS",
    "LOD_SHADOW_ORIG",
    "CAR_PARK_SCALE",
    "ANIM_LOD",
    "ADAPT_LOD",
    "PAD_CAM_ACCEL",
    "PAD_PORT_DZ",
];

fn setting(m: &Manifest, group: &str, r: &Row) -> String {
    let set = |i: usize| format!("{{ {}: {} }}", js(r.key), js(r.vals[i]));
    let from_game = m.launch_env.iter().find(|(k, _)| k == r.key);
    let default = from_game.and_then(|(_, v)| r.find(v)).unwrap_or(r.fallback);
    let help = match r.key {
        "UPSCALER" => "DLSS and DLAA need an NVIDIA RTX card. They and FSR 3 only work if you ticked them in the setup. FSR 1.0 is always there.",
        "FSR_FG" => "Shows extra frames in between. Needs AMD FSR 3, ticked in the setup. Best from a steady 60 FPS.",
        _ => r.hint,
    };
    let choices: Vec<String> = (0..r.vals.len())
        .map(|i| {
            // Without its number, "FSR Quality" could be either of the two.
            let name = if r.key == "UPSCALER" && r.names[i].starts_with("FSR ") {
                r.names[i]
                    .replace("FSR ", "FSR 3 ")
                    .replace("FSR 3 1.0", "FSR 1.0")
            } else {
                r.names[i].to_string()
            };
            format!(
                "        {{ \"label\": {}, \"set\": {} }}",
                js(&name),
                set(i)
            )
        })
        .collect();
    let mut t = String::from("    {\n");
    t.push_str(&format!("      \"id\": {},\n", js(&r.key.to_lowercase())));
    t.push_str(&format!("      \"label\": {},\n", js(r.label)));
    t.push_str(&format!("      \"group\": {},\n", js(group)));
    if ADVANCED.contains(&r.key) {
        t.push_str("      \"advanced\": true,\n");
    }
    t.push_str(&format!("      \"help\": {},\n", js(help)));
    t.push_str(&format!(
        "      \"choices\": [\n{}\n      ],\n",
        choices.join(",\n")
    ));
    t.push_str(&format!("      \"defaults\": {}\n    }}", set(default)));
    t
}

/// The text of `recomplauncher.json`. A test keeps the file in the repository the same as this.
pub fn manifest_json(m: &Manifest) -> String {
    let ids: Vec<String> = m.title_ids.iter().map(|i| js(i)).collect();
    let settings: Vec<String> = launch::all_rows()
        .iter()
        .flat_map(|(g, rows)| rows.iter().map(|r| setting(m, g, r)))
        .collect();
    let addon = |id: &str, args: &str, gpu: &str, license: &str| {
        let Some(a) = m.addons.iter().find(|a| a.id == id) else {
            return String::new();
        };
        let bytes: u64 = a.files.iter().map(|f| f.size).sum();
        format!(
            r#",
      {{
        "id": {}, "label": {},
        "note": {},
        "os": ["windows"],{gpu}
        "args": [{args}],
        "license": {{ "name": {}, "url": {} }}
      }}"#,
            js(id),
            js(&a.name),
            js(&format!(
                "{} Downloads {} MB from {}.",
                a.about,
                (bytes + 500_000) / 1_000_000,
                a.maker
            )),
            js(license),
            js(&format!(
                "https://github.com/{}/blob/{}/{}",
                a.repo, a.commit, a.license
            )),
        )
    };
    let link = js(&format!(
        "{{install}}/{}",
        m.link_name.as_deref().unwrap_or("game")
    ));
    format!(
        r#"{{
  "$schema": "https://recomplauncher.com/schema/recomplauncher.json",
  "format": 1,
  "name": {name},
  "repo": {repo},
  "inputs": [
    {{
      "id": "game",
      "role": "game",
      "label": "Your own copy of inFAMOUS: the European (BCES00220) or USA disc (BCUS98119) as a decrypted .iso or its folder, or the installed USA PlayStation Store version (the NPUA80480 folder)",
      "formats": [{{ "type": "folder" }}, {{ "type": "file", "extensions": ["iso"] }}],
      "check": {{ "ids": [{ids}] }}
    }},
    {{
      "id": "unlock",
      "role": "other",
      "optional": true,
      "label": "RPCS3 (rpcs3.exe) or your decrypted EBOOT.elf",
      "help": "Only for a copy that is still locked: its USRDIR folder has an EBOOT.BIN but no EBOOT.elf. An RPCS3 in the usual places is found without this.",
      "formats": [{{ "type": "file", "extensions": ["exe", "elf"] }}]
    }}
  ],
  "prepare": {{
    "program": [{exe}],
    "args": ["--prepare", "--game={{input:game}}", "--unlock={{input:unlock}}"],
    "label": "Building the game from your copy",
    "done": ["{{data}}/{BUILT}"],
    "keeps_copy": true,
    "options": [
      {{
        "id": "vs_build_tools",
        "label": "Microsoft Visual Studio Build Tools",
        "note": "Needed to build the game on your PC: installed if this PC doesn't have them. A few GB; Windows may ask for permission.",
        "os": ["windows"],
        "required": true,
        "args": ["--accept-vs-license"],
        "license": {{ "name": "Microsoft Visual Studio license terms", "url": "https://visualstudio.microsoft.com/license-terms/" }}
      }}{dlss}{fsr}
    ]
  }},
  "start": {{
    "program": [{exe}],
    "args": ["--play"],
    "opens": "game"
  }},
  "saves": ["{{data}}/gamedata/dev_hdd0/home/00000001/savedata", "{{data}}/gamedata/trophies", "{{data}}/settings.ini"],
  "folders": {{
    "game": [{{ "path": {link} }}],
    "mods": [{{ "path": "{{install}}/mods" }}],
    "logs": [{{ "path": "{{data}}/logs" }}]
  }},
  "actions": [
    {{ "id": "mods", "label": "Open Mods Folder", "open": "mods" }}
  ],
  "exit_codes": {{
    "{NO_GAME}": "Your copy of the game isn't where it was. Put it back, or choose it again with Set Up Again.",
    "{NO_BUILD}": "The game isn't built yet, or its build is missing. Press Set Up Again."
  }},
  "system": {{
    "windows": {{ "version": "10", "graphics": {{ "d3d12": "12_0" }} }},
    "minimum": {{
      "os": "Windows 10 or 11, 64-bit",
      "cpu": "Intel Core since 2013 or any AMD Ryzen, with AVX2",
      "cpu_features": ["avx2"],
      "gpu": "A graphics card with Direct3D 12",
      "ram": "16 GB",
      "storage": "About 12 GB"
    }},
    "notes": "The game is built on your PC from your own copy, which took about 9 minutes on a Ryzen 7 5800X3D and takes longer on slower ones. A processor without AVX2 gets a slower version."
  }},
  "config": [
    {{ "id": "main", "format": "ini", "file": [{{ "path": "{{data}}/settings.ini" }}] }}
  ],
  "settings": [
{settings}
  ]
}}
"#,
        name = js(&m.product),
        repo = js(m.update_repo.as_deref().unwrap_or("")),
        ids = ids.join(", "),
        exe = js(&format!("{}.exe", m.product)),
        dlss = addon(
            "dlss",
            r#""--dlss", "--accept-nvidia-license""#,
            "\n        \"gpu\": \"nvidia\",",
            "NVIDIA RTX SDKs license"
        ),
        fsr = addon(
            "fsr",
            r#""--fsr", "--accept-amd-license""#,
            "",
            "AMD FidelityFX SDK license"
        ),
        settings = settings.join(",\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn json_in_the_repository_is_current() {
        let m = Manifest::load(&repo().join("installer").join("infamous.toml")).unwrap();
        let have = std::fs::read_to_string(repo().join(JSON)).unwrap_or_default();
        assert!(
            have.replace("\r\n", "\n") == manifest_json(&m),
            "recomplauncher.json is out of date: run `infamous-installer launcher-file`"
        );
    }

    #[test]
    fn licenses_have_to_be_accepted() {
        let v = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(parse(&v("--prepare --dlss")).is_err());
        assert!(parse(&v("--prepare --fsr --accept-nvidia-license")).is_err());
        let a = parse(&v(
            "--prepare --game=D:/a --fsr --accept-amd-license --dlss --accept-nvidia-license",
        ))
        .unwrap();
        assert_eq!(a.addons, ["dlss", "fsr"]);
        assert_eq!(a.game, Some("D:/a".into()));
        assert!(!a.tools && a.unlock.is_none());
        assert!(parse(&v("--prepare --game= --accept-vs-license"))
            .unwrap()
            .game
            .is_none());
    }

    #[test]
    fn an_update_only_touches_what_changed() {
        let d = std::env::temp_dir().join(format!("restrike-managed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["a.c", "b.c", "README.md"] {
            std::fs::write(d.join(f), f).unwrap();
        }
        let list = |b: &str, readme: &str| -> BTreeMap<String, String> {
            [("a.c", "1"), ("b.c", b), ("README.md", readme)]
                .map(|(p, h)| (p.to_string(), h.to_string()))
                .into()
        };
        let time = |f: &str| std::fs::metadata(d.join(f)).unwrap().modified().unwrap();
        let first = list("1", "1");
        keep_times(&d, &first).unwrap();
        let (a, b) = (time("a.c"), time("b.c"));
        std::thread::sleep(Duration::from_millis(30));
        // the update writes everything again, with whatever time the zip had
        for f in ["a.c", "b.c"] {
            std::fs::write(d.join(f), f).unwrap();
            let h = std::fs::OpenOptions::new()
                .write(true)
                .open(d.join(f))
                .unwrap();
            h.set_modified(UNIX_EPOCH + Duration::from_secs(400_000_000))
                .unwrap();
        }
        let second = list("2", "1");
        keep_times(&d, &second).unwrap();
        assert_eq!(time("a.c"), a);
        assert!(time("b.c") > b);
        // texts don't make it another build
        assert_ne!(build_id(&first), build_id(&second));
        assert_eq!(build_id(&second), build_id(&list("2", "9")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_players_folder_is_never_cleared() {
        let d = std::env::temp_dir().join(format!("restrike-clear-{}", std::process::id()));
        let (theirs, copy) = (d.join("theirs"), d.join("copy"));
        for x in [&theirs, &copy] {
            std::fs::create_dir_all(x.join("PS3_GAME")).unwrap();
            std::fs::write(x.join(".copied-from-disc-image"), "x").unwrap();
        }
        assert!(inside(&copy.join("PS3_GAME"), &copy) && !inside(&theirs, &copy));
        // linked into the install, as a picked folder is
        let link = d.join("link");
        #[cfg(windows)]
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &theirs])
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&theirs, &link).is_ok();
        assert!(made);
        setup::forget_copied_disc(&link).unwrap();
        assert!(theirs.join("PS3_GAME").is_dir() && link.join("PS3_GAME").is_dir());
        assert!(inside(&theirs, &link));
        // no mark: not a copy made here
        std::fs::remove_file(copy.join(".copied-from-disc-image")).unwrap();
        setup::forget_copied_disc(&copy).unwrap();
        assert!(copy.is_dir());
        std::fs::write(copy.join(".copying-from-disc-image"), "x").unwrap();
        setup::forget_copied_disc(&copy).unwrap();
        assert!(!copy.exists());
        // a disc image chosen after a folder: written next to it, not into it
        let store = d.join("store");
        let g = game::Game {
            root: theirs.clone(),
            installed: true,
            usrdir: theirs.join("USRDIR"),
            sfo: Default::default(),
        };
        pipeline::link_game(&d, "store", &g).unwrap();
        for l in [&store, &link] {
            assert!(l.join("PS3_GAME").is_dir());
            pipeline::unlink_if_linked(l).unwrap();
            assert!(!l.exists() && theirs.join("PS3_GAME").is_dir());
        }
        // a real folder is left alone
        pipeline::unlink_if_linked(&theirs).unwrap();
        assert!(theirs.join("PS3_GAME").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_game_installs_into_the_data_folder() {
        let d = std::env::temp_dir().join(format!("restrike-hdd-{}", std::process::id()));
        let i = d.join("installer");
        std::fs::create_dir_all(&i).unwrap();
        std::fs::write(
            i.join("launch.txt"),
            "exe=game.exe\ncwd=recompdata\narg=x\n",
        )
        .unwrap();
        let hdd = || {
            crate::launch::Launch::load(&d)
                .unwrap()
                .env_value("PS3_HDD0_ROOT")
        };
        assert_eq!(hdd(), None);
        std::fs::write(d.join(FILES), "").unwrap();
        let want = d.join("recompdata").join("gamedata").join("dev_hdd0");
        assert_eq!(hdd(), Some(util::path_str(&want)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_the_download_counts_as_managed() {
        assert!(!is(&repo()));
        assert!(data_dir(&repo()).is_none() && eboot_dir(&repo(), "BCES00220").is_none());
    }
}
