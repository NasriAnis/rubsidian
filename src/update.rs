//! New versions: finding, fetching, checking and installing them. No UI.
//!
//! Every release has a list, `update.txt`, with its version and the SHA-256 of its files, and a signature
//! of that list. The key to check it with is part of the program, so nothing is run that was not signed by us,
//! wherever it was fetched from.
use anyhow::{Context as _, Result, bail, ensure};
use ring::{digest, signature};
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

const RELEASES: &str = "https://github.com/NasriAnis/rubsidian/releases";

/// The public key in hexadecimal; `scripts/update-key.sh` makes it. Without one, nothing is ever looked for.
const KEY: &str = include_str!("../assets/update.pub");

/// What this system updates from. The names are given in `build.yml`.
const FILE: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("rubsidian-linux-x86_64.tar.gz")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("rubsidian-macos-arm64.tar.gz")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("rubsidian-windows-x86_64-setup.exe")
} else {
    None
};

/// No file of ours is near this size.
const LARGEST: u64 = 500 << 20;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let version = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    /// The version of this program.
    pub fn this() -> Self {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("a version of three numbers")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How this copy of the program got here, which decides what can be done about a new version.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// Put there by `install-linux.sh`.
    Script(PathBuf),
    /// A macOS app that can be replaced.
    App(PathBuf),
    /// Put there by the Windows installer.
    Setup,
    /// One of our downloads, but not installed.
    Loose,
    /// Built from source or installed by a package manager: somebody else sees to new versions.
    Foreign,
}

impl Place {
    fn of(program: &Path, home: &Path) -> Self {
        let Some(folder) = program.parent() else { return Place::Foreign };
        if cfg!(windows) {
            return match () {
                _ if folder.join("unins000.exe").is_file() => Place::Setup,
                _ if folder.join("LICENSE-PDFium.txt").is_file() => Place::Loose,
                _ => Place::Foreign,
            };
        }
        if cfg!(target_os = "macos") {
            let Some(app) = program.ancestors().nth(3).filter(|app| app.extension().is_some_and(|e| e == "app")) else {
                return Place::Foreign;
            };
            // Opened from the disk image, or straight from Downloads, which macOS runs from a read-only copy.
            let elsewhere = app.starts_with("/Volumes") || app.to_string_lossy().contains("/AppTranslocation/");
            return if elsewhere { Place::Loose } else { Place::App(app.into()) };
        }
        match () {
            _ if program == home.join(".local/bin/rubsidian") => Place::Script(program.into()),
            _ if folder.join("LICENSE-PDFium.txt").is_file() => Place::Loose,
            _ => Place::Foreign,
        }
    }
}

/// A version newer than this one.
#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub version: Version,
    file: String,
    sha256: String,
}

/// How far a download is. Shared with whoever shows it.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    /// Zero until it is known.
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

/// What is left to do after installing.
#[derive(PartialEq, Debug)]
pub enum Next {
    /// Start this again.
    Restart(PathBuf),
    /// Get out of the way: the Windows installer waits for us to end, and starts the new version.
    Quit,
}

#[derive(Clone)]
pub struct Updater {
    pub releases: String,
    pub key: Vec<u8>,
    pub file: String,
    pub place: Place,
    pub version: Version,
    /// Ours alone, emptied before and after use.
    pub dir: PathBuf,
}

impl Updater {
    /// `dir` is where downloads go: a folder that only this user can write to.
    pub fn new(dir: PathBuf) -> Option<Self> {
        Some(Updater {
            releases: RELEASES.into(),
            key: from_hex(KEY.trim()).filter(|key| key.len() == 32)?,
            file: FILE?.into(),
            place: Place::of(&std::env::current_exe().ok()?, &std::env::home_dir()?),
            version: Version::this(),
            dir,
        })
    }

    /// Whether to look for new versions without being asked.
    pub fn automatic(&self) -> bool {
        self.place != Place::Foreign
    }

    /// Whether `install` can work here. Otherwise, people have to download the new version themselves.
    pub fn installs(&self) -> bool {
        !matches!(self.place, Place::Loose | Place::Foreign)
    }

    /// The page about a version, with its downloads.
    pub fn page(&self, version: Version) -> String {
        format!("{}/tag/v{version}", self.releases)
    }

    fn agent(&self, limit: Duration) -> ureq::Agent {
        #[allow(deprecated, reason = "the other one does not build with Rust alone")]
        let crypto = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(crypto))
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(self.releases.starts_with("https:"))
            .user_agent("rubsidian")
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(limit))
            .build()
            .into()
    }

    /// Asks for the latest version. `None` if this is it, or if it has nothing for this system.
    pub fn check(&self) -> Result<Option<Release>> {
        let agent = self.agent(Duration::from_secs(60));
        let fetch = |name: &str| -> Result<Option<Vec<u8>>> {
            match agent.get(format!("{}/latest/download/{name}", self.releases)).call() {
                Ok(mut answer) => Ok(Some(answer.body_mut().with_config().limit(1 << 16).read_to_vec()?)),
                // Releases from before there were updates have no list.
                Err(ureq::Error::StatusCode(404)) => Ok(None),
                Err(error) => Err(error.into()),
            }
        };
        let Some(list) = fetch("update.txt")? else { return Ok(None) };
        let signed = fetch("update.txt.sig")?.context("the release is not signed")?;
        self.read_list(&list, &signed)
    }

    fn read_list(&self, list: &[u8], signed: &[u8]) -> Result<Option<Release>> {
        let key = signature::UnparsedPublicKey::new(&signature::ED25519, &self.key);
        ensure!(key.verify(list, signed).is_ok(), "the release is not signed by Rubsidian");
        let mut lines = std::str::from_utf8(list)?.lines();
        let version = lines.next().and_then(|line| Version::parse(line.strip_prefix("version ")?));
        let version = version.context("the list of the release makes no sense")?;
        if version <= self.version {
            return Ok(None);
        }
        // As written by sha256sum.
        let file = lines.filter_map(|line| line.split_once("  ")).find(|(_, name)| *name == self.file);
        Ok(file.map(|(sha256, name)| Release { version, file: name.into(), sha256: sha256.into() }))
    }

    /// Fetches the file of a release and makes sure that it is the right one.
    pub fn download(&self, release: &Release, progress: &Progress) -> Result<PathBuf> {
        fs::remove_dir_all(&self.dir).ok();
        fs::create_dir_all(&self.dir)?;
        let url = format!("{}/download/v{}/{}", self.releases, release.version, release.file);
        let mut answer = self.agent(Duration::from_secs(30 * 60)).get(url).call()?;
        progress.total.store(answer.body().content_length().unwrap_or(0), Relaxed);
        let mut body = answer.body_mut().with_config().limit(LARGEST).reader();
        let path = self.dir.join(&release.file);
        let mut out = fs::File::create(&path)?;
        let mut hash = digest::Context::new(&digest::SHA256);
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = body.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            ensure!(!progress.stop.load(Relaxed), "stopped");
            hash.update(&buffer[..read]);
            out.write_all(&buffer[..read])?;
            progress.done.fetch_add(read as u64, Relaxed);
        }
        out.sync_all()?;
        let hash: String = hash.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        if hash != release.sha256 {
            fs::remove_file(&path).ok();
            bail!("the download is damaged");
        }
        Ok(path)
    }

    /// Puts a downloaded version in the place of this one. If it fails, this one is still there.
    pub fn install(&self, release: &Release, file: &Path) -> Result<Next> {
        let next = match &self.place {
            Place::Script(program) => {
                let new = unpack(file, &self.dir.join("new"))?;
                starts(&new.join("rubsidian"), release.version)?;
                // Three up from `.local/bin/rubsidian`.
                let home = program.ancestors().nth(3).context("no home folder")?;
                let done = Command::new("sh").arg("install-linux.sh").current_dir(&new).env("HOME", home).output()?;
                ensure!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr).trim());
                Next::Restart(program.clone())
            }
            Place::App(app) => {
                // Next to the app, as files can only be swapped within one disk.
                let work = app.with_file_name(".rubsidian-update");
                fs::remove_dir_all(&work).ok();
                let swapped = swap_app(app, file, &work, release.version);
                // Unless it holds the only copy.
                if app.exists() {
                    fs::remove_dir_all(&work).ok();
                }
                swapped?;
                Next::Restart(app.clone())
            }
            Place::Setup => {
                // Shows how far it is, and asks nothing.
                Command::new(file).args(["/SILENT", "/SP-", "/NORESTART", "/update=1"]).spawn()?;
                return Ok(Next::Quit);
            }
            Place::Loose | Place::Foreign => bail!("this copy was not installed"),
        };
        fs::remove_dir_all(&self.dir).ok();
        Ok(next)
    }
}

/// Unpacks a download into `to` and returns the one folder in it.
fn unpack(file: &Path, to: &Path) -> Result<PathBuf> {
    fs::create_dir_all(to)?;
    let done = Command::new("tar").arg("xzf").arg(file).arg("-C").arg(to).output().context("tar")?;
    ensure!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr).trim());
    Ok(fs::read_dir(to)?.next().context("the download is empty")??.path())
}

/// Tries whether a program runs on this system, before anything depends on it. On Linux, it may need a newer glibc.
fn starts(program: &Path, version: Version) -> Result<()> {
    let said = Command::new(program).arg("--version").output();
    let fine = said.is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == format!("rubsidian {version}").as_bytes());
    ensure!(fine, "version {version} does not run on this system");
    Ok(())
}

fn swap_app(app: &Path, file: &Path, work: &Path, version: Version) -> Result<()> {
    let new = unpack(file, work)?.join("Rubsidian.app");
    starts(&new.join("Contents/MacOS/rubsidian"), version)?;
    let old = work.join("old.app");
    fs::rename(app, &old)?;
    if let Err(error) = fs::rename(&new, app) {
        fs::rename(&old, app).with_context(|| format!("the app is now at {}", old.display()))?;
        return Err(error.into());
    }
    Ok(())
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    fn updater(key: &[u8], place: Place, dir: &Path) -> Updater {
        Updater {
            releases: "http://127.0.0.1:1".into(),
            key: key.into(),
            file: "new.tar.gz".into(),
            place,
            version: Version(1, 2, 3),
            dir: dir.join("update"),
        }
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("1.10.0") > version("1.9.9") && version("2.0.0") > version("1.10.0"));
        assert_eq!(version("1.2.3").to_string(), "1.2.3");
        for wrong in ["", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.x", "1.2.3-beta"] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
        assert_eq!(Version::this().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn only_signed_and_newer_releases_count() {
        let pair = signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let updater = updater(pair.public_key().as_ref(), Place::Loose, Path::new(""));
        let read = |list: &str| updater.read_list(list.as_bytes(), pair.sign(list.as_bytes()).as_ref());
        let list = "version 1.3.0\nab12  other.zip\ncd34  new.tar.gz\n";
        let release = read(list).unwrap().unwrap();
        assert_eq!((release.version, release.sha256.as_str()), (Version(1, 3, 0), "cd34"));
        // The same version, an older one, and one that is not built for this system.
        for list in ["version 1.2.3\ncd34  new.tar.gz", "version 1.2.2\ncd34  new.tar.gz", "version 1.3.0\nab12  other.zip"] {
            assert_eq!(read(list).unwrap(), None);
        }
        assert!(read("nonsense").is_err());
        // Changed after signing, and signed by somebody else.
        let signed = pair.sign(list.as_bytes());
        assert!(updater.read_list(list.replace("cd34", "cd35").as_bytes(), signed.as_ref()).is_err());
        let other = signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        assert!(updater.read_list(list.as_bytes(), other.sign(list.as_bytes()).as_ref()).is_err());
        assert!(updater.read_list(list.as_bytes(), b"").is_err());
    }

    #[test]
    fn the_key_is_usable_or_absent() {
        let key = KEY.trim();
        assert!(key.is_empty() || from_hex(key).is_some_and(|key| key.len() == 32));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_how_it_was_installed() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let installed = home.join(".local/bin/rubsidian");
        assert_eq!(Place::of(&installed, home), Place::Script(installed));
        assert_eq!(Place::of(Path::new("/usr/bin/rubsidian"), home), Place::Foreign);
        assert_eq!(Place::of(&home.join("rubsidian"), home), Place::Foreign);
        fs::write(home.join("LICENSE-PDFium.txt"), "").unwrap();
        assert_eq!(Place::of(&home.join("rubsidian"), home), Place::Loose);
    }

    /// A stand-in for the program, which says its version and nothing else.
    #[cfg(unix)]
    fn program(path: &Path, version: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\necho rubsidian {version}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    fn pack(folder: &Path, to: &Path) {
        let (parent, name) = (folder.parent().unwrap(), folder.file_name().unwrap());
        assert!(Command::new("tar").arg("czf").arg(to).arg("-C").arg(parent).arg(name).status().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn replaces_what_the_script_installed() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("home/.local/bin/rubsidian");
        program(&installed, "1.2.3");
        let new = dir.path().join("rubsidian-linux");
        program(&new.join("rubsidian"), "1.3.0");
        fs::write(new.join("install-linux.sh"), "cp rubsidian \"$HOME/.local/bin/rubsidian\"").unwrap();
        let file = dir.path().join("new.tar.gz");
        pack(&new, &file);
        let updater = updater(&[], Place::Script(installed.clone()), dir.path());
        let release = |version| Release { version, file: "new.tar.gz".into(), sha256: String::new() };
        // One that does not run, or is not what it says, changes nothing.
        assert!(updater.install(&release(Version(1, 4, 0)), &file).is_err());
        assert!(fs::read_to_string(&installed).unwrap().contains("1.2.3"));
        assert_eq!(updater.install(&release(Version(1, 3, 0)), &file).unwrap(), Next::Restart(installed.clone()));
        assert!(fs::read_to_string(&installed).unwrap().contains("1.3.0"));
        assert!(!updater.dir.exists());
    }

    #[cfg(unix)]
    #[test]
    fn swaps_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Applications/Rubsidian.app");
        let inside = "Contents/MacOS/rubsidian";
        program(&app.join(inside), "1.2.3");
        let new = dir.path().join("rubsidian-macos");
        program(&new.join("Rubsidian.app").join(inside), "1.3.0");
        let file = dir.path().join("new.tar.gz");
        pack(&new, &file);
        let updater = updater(&[], Place::App(app.clone()), dir.path());
        let release = |version| Release { version, file: "new.tar.gz".into(), sha256: String::new() };
        assert!(updater.install(&release(Version(1, 4, 0)), &file).is_err());
        assert!(fs::read_to_string(app.join(inside)).unwrap().contains("1.2.3"));
        assert_eq!(updater.install(&release(Version(1, 3, 0)), &file).unwrap(), Next::Restart(app.clone()));
        assert!(fs::read_to_string(app.join(inside)).unwrap().contains("1.3.0"));
        // Nothing is left beside it.
        assert_eq!(fs::read_dir(dir.path().join("Applications")).unwrap().count(), 1);
    }
}
