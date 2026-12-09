// SPDX-License-Identifier: AGPL-3.0-or-later
//! Updating Beamistry from inside the app.
//!
//! Looks at the GitHub releases, downloads the file for this system, checks
//! it against the release's `SHA256SUMS.txt`, and swaps it in:
//!
//! - **macOS:** mounts the `.dmg` and replaces `Beamistry.app`.
//! - **Windows:** renames the running `.exe` aside and writes the new one
//!   in its place (Windows allows renaming a running program).
//! - **Linux:** unpacks the `.tar.gz` and replaces the binary.
//!
//! The new version starts when the user presses Restart. Builds made from
//! source are never replaced: update those with `git pull`.

use std::cmp::Ordering;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Deserialize;

/// Where releases are published.
pub const REPO: &str = "MCervi42/Beamistry";
/// The same repository by its number, which stays the same when the
/// repository is renamed (names only redirect from earlier names).
pub const REPO_ID: u64 = 1_487_357_786;
/// The project page on GitHub.
pub const REPO_URL: &str = "https://github.com/MCervi42/Beamistry";

/// This build's version: the release tag when built by the release
/// workflow, otherwise the version in Cargo.toml.
pub fn current_version() -> &'static str {
    option_env!("BEAMISTRY_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

// ---- versions -------------------------------------------------------------

/// A semantic version: 1.2.3 or 1.2.3-beta.4 (a leading v or V is ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next()?; // build metadata doesn't count
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let mut n = core.split('.').map(|x| x.parse::<u64>().ok());
        let core = [
            n.next()??,
            n.next().unwrap_or(Some(0))?,
            n.next().unwrap_or(Some(0))?,
        ];
        Some(Self { core, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // 1.0.0 > 1.0.0-beta
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---- releases -------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.tag_name)
    }

    /// The download for this system, by the names the release workflow uses.
    pub fn asset_for_this_system(&self) -> Option<&Asset> {
        let suffix = if cfg!(target_os = "macos") {
            "-macOS.dmg"
        } else if cfg!(windows) {
            "-windows-x64.exe"
        } else {
            "-linux-x64.tar.gz"
        };
        self.assets.iter().find(|a| a.name.ends_with(suffix))
    }

    fn checksums(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == "SHA256SUMS.txt")
    }
}

/// The newest release newer than `current`, if any.
pub fn newest<'a>(
    releases: &'a [Release],
    current: &Version,
    prereleases: bool,
) -> Option<&'a Release> {
    releases
        .iter()
        .filter(|r| !r.draft && (prereleases || !r.prerelease))
        .filter_map(|r| Some((r.version()?, r)))
        .filter(|(v, r)| v > current && r.asset_for_this_system().is_some())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r)
}

// ---- SHA-256 ------------------------------------------------------------

/// SHA-256 of `data`, as lower-case hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// The expected hash for `file` in a `sha256sum` listing.
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, name) = l.trim().split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file).then(|| hash.to_lowercase())
    })
}

// ---- the updater ----------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        notes: String,
        page: String,
    },
    Downloading {
        version: String,
        done: u64,
        total: u64,
    },
    /// Installed; takes effect after a restart.
    Ready {
        version: String,
    },
    Failed(String),
}

#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    release: Arc<Mutex<Option<Release>>>,
    ctx: Option<egui::Context>,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Idle)),
            release: Arc::new(Mutex::new(None)),
            ctx: None,
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .user_agent(format!("Beamistry/{}", current_version()))
        .build()
        .into()
}

/// Why this copy can't replace itself, if it can't.
pub fn self_update_blocker() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let s = exe.to_string_lossy();
    if s.contains("/target/debug/")
        || s.contains("/target/release/")
        || s.contains("\\target\\debug\\")
        || s.contains("\\target\\release\\")
    {
        return Some(
            "This copy was built from source: update it with git pull and cargo build.".into(),
        );
    }
    if cfg!(target_os = "macos") && app_bundle(&exe).is_none() {
        return Some(
            "Beamistry isn't running from Beamistry.app, so it can't replace itself.".into(),
        );
    }
    None
}

fn app_bundle(exe: &Path) -> Option<PathBuf> {
    let b = exe.ancestors().nth(3)?;
    (b.extension()? == "app").then(|| b.to_path_buf())
}

impl Updater {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            ctx: Some(ctx.clone()),
            ..Default::default()
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().expect("update state").clone()
    }

    fn set(&self, s: State) {
        *self.state.lock().expect("update state") = s;
        if let Some(c) = &self.ctx {
            c.request_repaint();
        }
    }

    fn busy(&self) -> bool {
        matches!(self.state(), State::Checking | State::Downloading { .. })
    }

    /// Looks for a newer release in the background.
    pub fn check(&self, prereleases: bool) {
        if self.busy() || matches!(self.state(), State::Ready { .. }) {
            return;
        }
        self.set(State::Checking);
        let me = self.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<Option<Release>, String> {
                // By number first: it works whatever the repository is called.
                let urls = [
                    format!("https://api.github.com/repositories/{REPO_ID}/releases?per_page=20"),
                    format!("https://api.github.com/repos/{REPO}/releases?per_page=20"),
                ];
                let mut last_err = String::new();
                let mut found = None;
                for url in &urls {
                    match agent()
                        .get(url)
                        .header("Accept", "application/vnd.github+json")
                        .call()
                    {
                        Ok(mut resp) => {
                            found = Some(
                                resp.body_mut()
                                    .read_json::<Vec<Release>>()
                                    .map_err(|e| e.to_string())?,
                            );
                            break;
                        }
                        Err(e) => last_err = format!("couldn't reach GitHub ({e})"),
                    }
                }
                let releases = found.ok_or(last_err)?;
                let current = Version::parse(current_version()).ok_or("bad version")?;
                Ok(newest(&releases, &current, prereleases).cloned())
            })();
            match r {
                Ok(Some(rel)) => {
                    me.set(State::Available {
                        version: rel.tag_name.trim_start_matches(['v', 'V']).to_string(),
                        notes: rel.body.clone().unwrap_or_default(),
                        page: rel.html_url.clone(),
                    });
                    *me.release.lock().expect("release") = Some(rel);
                }
                Ok(None) => me.set(State::UpToDate),
                Err(e) => me.set(State::Failed(e)),
            }
        });
    }

    /// Downloads, verifies and installs the release found by [`check`].
    pub fn install(&self) {
        if self.busy() {
            return;
        }
        let Some(rel) = self.release.lock().expect("release").clone() else {
            return;
        };
        if let Some(why) = self_update_blocker() {
            self.set(State::Failed(why));
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let version = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
            let r = me.download_and_install(&rel, &version);
            me.set(match r {
                Ok(()) => State::Ready { version },
                Err(e) => State::Failed(e),
            });
        });
    }

    fn download_and_install(&self, rel: &Release, version: &str) -> Result<(), String> {
        let asset = rel
            .asset_for_this_system()
            .ok_or("this release has no download for your system")?;
        let sums_asset = rel
            .checksums()
            .ok_or("this release has no checksums (SHA256SUMS.txt), so it can't be checked. Download it from the Releases page instead.")?;
        let sums = String::from_utf8_lossy(&self.fetch(sums_asset, version, false)?).to_string();
        let want = expected_hash(&sums, &asset.name)
            .ok_or("the checksum list doesn't mention the download")?;
        let data = self.fetch(asset, version, true)?;
        let got = sha256_hex(&data);
        if got != want {
            return Err(
                "the download is damaged (checksum mismatch). Nothing was changed; try again."
                    .into(),
            );
        }
        let dir = std::env::temp_dir().join(format!("beamistry-update-{version}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(&asset.name);
        std::fs::write(&file, &data).map_err(|e| e.to_string())?;
        let r = install_file(&file, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    fn fetch(&self, asset: &Asset, version: &str, progress: bool) -> Result<Vec<u8>, String> {
        let mut resp = agent()
            .get(&asset.browser_download_url)
            .header("Accept", "application/octet-stream")
            .call()
            .map_err(|e| format!("download failed ({e})"))?;
        let total = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .unwrap_or(asset.size);
        let mut reader = resp.body_mut().with_config().limit(1 << 30).reader();
        let mut out = Vec::with_capacity(total as usize);
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("download failed ({e})"))?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            if progress {
                self.set(State::Downloading {
                    version: version.to_string(),
                    done: out.len() as u64,
                    total,
                });
            }
        }
        Ok(out)
    }
}

fn run(cmd: &mut std::process::Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Puts the downloaded file in place of the running copy.
fn install_file(file: &Path, work: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let denied = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            "no permission to replace Beamistry where it's installed. Move it to a folder you own (or Applications), or update by hand.".to_string()
        } else {
            e.to_string()
        }
    };
    if cfg!(target_os = "macos") {
        let bundle = app_bundle(&exe).ok_or("not running from Beamistry.app")?;
        // An update from before the rename installed Beamistry.app next to it.
        let renamed = bundle.with_file_name("Beamistry.app");
        let bundle = if bundle.exists() { bundle } else { renamed };
        let mount = work.join("mnt");
        std::fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
        run(std::process::Command::new("hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(file))
        .map_err(|e| format!("couldn't open the .dmg: {e}"))?;
        let result = (|| {
            let src = std::fs::read_dir(&mount)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "app"))
                .ok_or("the .dmg has no app in it")?;
            // The app's own name from the download: OpenLaser.app becomes
            // Beamistry.app.
            let target = src
                .file_name()
                .map_or_else(|| bundle.clone(), |n| bundle.with_file_name(n));
            let new = target.with_extension("app.new");
            let old = bundle.with_extension("app.old");
            let _ = std::fs::remove_dir_all(&new);
            let _ = std::fs::remove_dir_all(&old);
            run(std::process::Command::new("ditto").arg(&src).arg(&new))
                .map_err(|e| format!("couldn't copy the new app: {e}"))?;
            std::fs::rename(&bundle, &old).map_err(denied)?;
            if let Err(e) = std::fs::rename(&new, &target) {
                let _ = std::fs::rename(&old, &bundle); // put the old one back
                return Err(denied(e));
            }
            let _ = std::fs::remove_dir_all(&old);
            Ok(())
        })();
        let _ = run(std::process::Command::new("hdiutil")
            .arg("detach")
            .arg(&mount)
            .arg("-force"));
        result
    } else if cfg!(windows) {
        let old = exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(denied)?;
        if let Err(e) = std::fs::copy(file, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(denied(e));
        }
        Ok(())
    } else {
        run(std::process::Command::new("tar")
            .arg("-xzf")
            .arg(file)
            .arg("-C")
            .arg(work))
        .map_err(|e| format!("couldn't unpack: {e}"))?;
        // Releases before the rename were packed as OpenLaser/openlaser.
        let new_bin = [("Beamistry", "beamistry"), ("OpenLaser", "openlaser")]
            .iter()
            .map(|(d, b)| work.join(d).join(b))
            .find(|p| p.is_file())
            .ok_or("the download has no Beamistry program in it")?;
        let staged = exe.with_extension("new");
        std::fs::copy(&new_bin, &staged).map_err(denied)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::rename(&staged, &exe).map_err(denied)
    }
}

/// Starts the updated copy. The caller then closes this one.
pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if cfg!(target_os = "macos") {
        let bundle = app_bundle(&exe).ok_or("not running from Beamistry.app")?;
        std::process::Command::new("open")
            .arg("-n")
            .arg(bundle)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else {
        std::process::Command::new(exe)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Removes what an earlier update left behind (the old Windows .exe).
pub fn clean_up_after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_like_semver() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.1.0-alpha.2") > v("0.1.0-alpha.1"));
        assert!(v("0.1.0-alpha.10") > v("0.1.0-alpha.9"));
        assert!(v("0.1.0") > v("0.1.0-alpha.2"));
        assert!(v("0.1.0-beta") > v("0.1.0-alpha.5"));
        assert!(v("V1.2") > v("v1.1.9"));
        assert_eq!(v("v0.1.0"), v("0.1.0"));
        assert!(Version::parse("nightly").is_none());
    }

    #[test]
    fn sha256_matches_known_values() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let long = vec![b'a'; 1000];
        assert_eq!(
            sha256_hex(&long),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
        let sums = "aaa  Beamistry-1-macOS.dmg\nBBB *Beamistry-1-windows-x64.exe\n";
        assert_eq!(
            expected_hash(sums, "Beamistry-1-windows-x64.exe").as_deref(),
            Some("bbb")
        );
        assert_eq!(expected_hash(sums, "nope"), None);
    }

    #[test]
    fn picks_the_newest_allowed_release_for_this_system() {
        let asset = |v: &str| Asset {
            name: format!(
                "Beamistry-{v}{}",
                if cfg!(target_os = "macos") {
                    "-macOS.dmg"
                } else if cfg!(windows) {
                    "-windows-x64.exe"
                } else {
                    "-linux-x64.tar.gz"
                }
            ),
            browser_download_url: String::new(),
            size: 0,
        };
        let rel = |tag: &str, pre: bool| Release {
            tag_name: tag.into(),
            body: None,
            html_url: String::new(),
            draft: false,
            prerelease: pre,
            assets: vec![asset(tag)],
        };
        let list = vec![
            rel("v0.1.0-alpha.1", true),
            rel("v0.1.0-alpha.3", true),
            rel("v0.0.9", false),
        ];
        let cur = Version::parse("0.1.0-alpha.2").unwrap();
        assert_eq!(
            newest(&list, &cur, true).unwrap().tag_name,
            "v0.1.0-alpha.3"
        );
        assert!(
            newest(&list, &cur, false).is_none(),
            "only older stable releases"
        );
        let none = Version::parse("0.1.0-alpha.3").unwrap();
        assert!(newest(&list, &none, true).is_none());
    }
}
