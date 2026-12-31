//! Asks GitHub whether there is a newer version, fetches its installer, and starts it when the owner of the PC wants that.
//! Only published versions count. Nothing about the PC or the projects is sent.
//! `MPP_UPDATES` names another address to ask, for tests.
use crate::app::{App, Dialog, VERSION};
use crate::media::Res;
use crate::work::{Lane, Task};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const ASK: &str = "https://api.github.com/repos/obdow/motion-picture-pro/releases?per_page=30";
const FILES: &str = "https://github.com/obdow/motion-picture-pro/releases/download/";
/// Every version with its text.
pub const PAGE: &str = "https://github.com/obdow/motion-picture-pro/releases";
const DAY: u64 = 24 * 3600 * 1000;

/// A version that can be had.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub version: String,
    /// What is new, as GitHub keeps it.
    pub notes: String,
    pub size: u64,
    from: String,
    /// The checksum of the installer (SHA-256).
    sum: String,
}
#[derive(Default)]
pub struct Updates {
    /// The app asks at the moment.
    asking: bool,
    /// Not before this, because the last try did not work.
    wait: u64,
    /// The installer that was fetched and found whole.
    ready: Option<(String, PathBuf)>,
}

/// Numbers to compare. A version for testing (2.1.0-beta.1) comes before the finished one.
fn order(v: &str) -> Option<([u64; 3], u64)> {
    let (n, early) = v.split_once('-').map_or((v, None), |(n, e)| (n, Some(e)));
    let l: Vec<u64> = n.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let early = match early {
        None => u64::MAX,
        Some(e) => e.strip_prefix("beta.")?.parse().ok()?,
    };
    Some((l.try_into().ok()?, early))
}
fn newer(v: &str, than: &str) -> bool {
    order(v).zip(order(than)).is_some_and(|(a, b)| a > b)
}
/// The newest version in GitHub's answer, if it is newer than `now`. Versions for testing are only for those who have one.
fn newest(answer: &str, now: &str, files: &str) -> Res<Option<Offer>> {
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        size: u64,
        digest: Option<String>,
        browser_download_url: String,
    }
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        prerelease: bool,
        body: Option<String>,
        assets: Vec<Asset>,
    }
    let l: Vec<Release> = serde_json::from_str(answer).map_err(|_| "GitHub's answer could not be read. Try again later.")?;
    let testing = now.contains('-');
    let l = l.into_iter().filter(|r| !r.draft && (testing || !r.prerelease)).filter_map(|r| {
        let version = r.tag_name.strip_prefix('v').filter(|v| newer(v, now))?.to_string();
        let a = r.assets.into_iter().find(|a| a.name.ends_with(&format!("-{version}.exe")) && a.browser_download_url.starts_with(files))?;
        let sum = a.digest.as_deref()?.strip_prefix("sha256:")?.to_lowercase();
        Some(Offer { version, notes: r.body.unwrap_or_default(), size: a.size, from: a.browser_download_url, sum })
    });
    Ok(l.max_by_key(|o| order(&o.version)))
}
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    // GitHub wants to know a name. The version stays here.
    let c = ureq::Agent::config_builder().tls_config(tls).user_agent("Motion-Picture-Pro").https_only(test_address().is_none());
    c.timeout_connect(Some(Duration::from_secs(20))).build().into()
}
fn test_address() -> Option<String> {
    std::env::var("MPP_UPDATES").ok().filter(|a| !a.is_empty())
}
fn ask() -> Res<Option<Offer>> {
    let test = test_address();
    let files = test.as_ref().map_or(FILES, |t| t.rsplit_once('/').map_or("", |t| t.0));
    let r = agent().get(test.as_deref().unwrap_or(ASK)).config().timeout_global(Some(Duration::from_secs(30))).build().call();
    let mut r = r.map_err(|e| match e {
        ureq::Error::StatusCode(403 | 429) => "GitHub gets too many questions from your network right now. Try again in an hour.",
        ureq::Error::StatusCode(_) => "GitHub has a problem right now. Try again later.",
        _ => "GitHub could not be reached. Check your internet connection and try again.",
    })?;
    let t = r.body_mut().read_to_string().map_err(|_| "The connection to GitHub was interrupted. Try again.")?;
    newest(&t, VERSION, files)
}

fn folder() -> PathBuf {
    crate::prefs::data().join("updates")
}
fn sum(f: &Path, t: Option<&Task>) -> Res<String> {
    let mut c = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
    let mut f = std::fs::File::open(f).map_err(|e| e.to_string())?;
    let mut b = vec![0; 1 << 18];
    loop {
        if let Some(t) = t {
            t.check()?;
        }
        match f.read(&mut b).map_err(|e| e.to_string())? {
            0 => return Ok(c.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()),
            n => c.update(&b[..n]),
        }
    }
}
/// Fetches the installer. Gives its place only when it is exactly the file that was published.
fn fetch(o: &Offer, dir: &Path, t: &Task) -> Res<PathBuf> {
    let full = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::StorageFull => "The disk is full. Free up space and try again.".to_string(),
        _ => format!("The installer could not be saved: {e}"),
    };
    // The name comes from numbers that were checked, never from the answer.
    order(&o.version).ok_or("That version has no usable number")?;
    let to = dir.join(format!("Motion-Picture-Pro-Setup-{}.exe", o.version));
    // It may be there since the last time.
    if to.metadata().is_ok_and(|m| m.len() == o.size) && sum(&to, Some(t))? == o.sum {
        return Ok(to);
    }
    _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(full)?;
    let part = to.with_extension("part");
    let r = agent().get(&o.from).call().map_err(|_| "The download failed. Check your internet connection and try again.")?;
    let mut r = r.into_body().into_reader();
    let mut f = std::fs::File::create(&part).map_err(full)?;
    let (mut b, mut got) = (vec![0; 1 << 17], 0);
    loop {
        t.check()?;
        let n = r.read(&mut b).map_err(|_| "The download was interrupted. Try again.")?;
        got += n as u64;
        if n == 0 || got > o.size {
            break;
        }
        f.write_all(&b[..n]).map_err(full)?;
        t.set((got as f64 / o.size as f64).min(0.99));
    }
    f.sync_all().map_err(full)?;
    drop(f);
    if got != o.size || sum(&part, Some(t))? != o.sum {
        _ = std::fs::remove_file(&part);
        return Err("The file did not arrive whole, so it was deleted. Try again.".into());
    }
    std::fs::rename(&part, &to).map_err(full)?;
    Ok(to)
}
/// Starts the installer. It waits until the app is closed.
fn start(f: &Path, more: &[&str]) -> Res<()> {
    let mut c = std::process::Command::new(f);
    // Not in the app's own folder, which it replaces.
    c.arg("/UPDATE").args(more).current_dir(std::env::temp_dir());
    c.spawn().map(|_| ()).map_err(|e| format!("The installer could not start: {e}"))
}

/// What GitHub shows as a text with marks, as lines. The first value says that a line is a heading.
pub fn plain(notes: &str) -> Vec<(bool, String)> {
    let mut out = vec![];
    for l in notes.lines().map(str::trim) {
        // The installation is explained there, which is not needed here.
        if l.is_empty() || l.starts_with("<!--") || l.starts_with("**Install:**") {
            continue;
        }
        let head = l.starts_with('#') || l.len() > 4 && l.starts_with("**") && l.ends_with("**") && l.matches("**").count() == 2;
        let mut s = l.trim_start_matches('#').trim().replace("**", "").replace('`', "");
        // [text](address) keeps its text.
        while let Some((a, z)) = s.find("](").and_then(|m| Some((s[..m].rfind('[')?, m + s[m..].find(')')?))) {
            let m = a + s[a..].find("](").unwrap_or(0);
            s = format!("{}{}{}", &s[..a], &s[a + 1..m], &s[z + 1..]);
        }
        if let Some(t) = s.strip_prefix("- ") {
            s = format!("• {t}");
        }
        out.push((head, s));
    }
    out
}

impl App {
    /// Asks once a day, without a word when that does not work.
    pub fn watch_updates(&mut self) {
        let now = crate::prefs::now_ms();
        let last = self.prefs.update_asked;
        // A clock that was wrong once must not stop this for years.
        let due = last > now || now - last >= DAY;
        if self.prefs.updates && due && !self.updates.asking && now >= self.updates.wait && self.probe.is_none() {
            // The start of the app comes first.
            self.ask_for_updates(Duration::from_secs(if self.updates.wait == 0 { 5 } else { 0 }), |_, _| {});
        }
    }
    fn ask_for_updates(&mut self, wait: Duration, then: impl FnOnce(&mut App, Res<Option<Offer>>) + Send + 'static) {
        self.updates.asking = true;
        let work = move || {
            std::thread::sleep(wait);
            let r = ask();
            if matches!(r, Ok(None)) {
                // Installers that did their work.
                _ = std::fs::remove_dir_all(folder());
            }
            r
        };
        self.work.aside(work, move |a, r| {
            a.updates.asking = false;
            match &r {
                Ok(o) => {
                    a.prefs.update_asked = crate::prefs::now_ms();
                    a.prefs.update = o.clone();
                    a.prefs.save();
                }
                Err(e) => {
                    println!("Looking for updates: {e}");
                    a.updates.wait = crate::prefs::now_ms() + 3600 * 1000;
                }
            }
            then(a, r);
        });
    }
    /// From the menu: always says something.
    pub fn check_for_updates(&mut self) {
        self.say("Looking for a newer version…");
        self.ask_for_updates(Duration::ZERO, |a, r| match r {
            Ok(Some(o)) => {
                a.toast = None;
                if a.ui.dialog.is_none() {
                    a.ui.dialog = Some(Dialog::Update(o));
                }
            }
            Ok(None) => a.done(format!("Version {VERSION} is the newest")),
            Err(e) => a.error(e),
        });
    }
    /// The version to tell about.
    pub fn offered(&self) -> Option<&Offer> {
        let wanted = |o: &&Offer| self.prefs.updates && self.prefs.skipped != o.version || self.update_ready(o);
        self.prefs.update.as_ref().filter(|o| newer(&o.version, VERSION)).filter(wanted)
    }
    pub fn update_ready(&self, o: &Offer) -> bool {
        self.updates.ready.as_ref().is_some_and(|r| r.0 == o.version)
    }
    pub fn skip_update(&mut self, o: &Offer) {
        self.prefs.skipped = o.version.clone();
        self.updates.ready = None;
        self.prefs.save();
    }
    /// Downloads the installer in the background. Editing goes on.
    pub fn get_update(&mut self, o: Offer) {
        if self.work.list.iter().any(|t| t.kind == "update") {
            return;
        }
        self.prefs.skipped.clear();
        let t = Task::new("update", &format!("Downloading version {}", o.version), None);
        let v = o.version.clone();
        self.work.task(
            t,
            Lane::Fast,
            move |t| fetch(&o, &folder(), t),
            move |a, f| {
                a.done(format!("Version {v} is ready to install"));
                a.updates.ready = Some((v, f));
            },
        );
    }
    /// Closes the app as usual, with the question about unsaved changes, and starts the installer at the very end.
    pub fn install_update(&mut self) {
        if let Some((_, f)) = self.updates.ready.clone() {
            self.quit_for(Some(f));
        }
    }
}
/// The last thing before the app closes.
pub fn install(f: &Path) {
    if let Err(e) = start(f, &[]) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Motion Picture Pro")
            .set_description(format!("{e}\n\nYou can start it yourself:\n{}", f.display()))
            .show();
    }
}
/// `--update`: does everything without the window. With `MPP_UPDATES` it also installs, silently.
pub fn test() -> Res<()> {
    let Some(o) = ask()? else {
        println!("ok   GitHub answered: version {VERSION} is the newest");
        return Ok(());
    };
    println!("ok   Version {} is newer than {VERSION}, {} bytes", o.version, o.size);
    if test_address().is_none() {
        return Ok(());
    }
    let t = Task::new("update", "", None);
    let dir = std::env::temp_dir().join("motion-picture-pro-update");
    let wrong = Offer { sum: "0".repeat(64), ..o.clone() };
    match fetch(&wrong, &dir, &t) {
        Err(e) => println!("ok   A changed file is refused: {e}"),
        Ok(_) => return Err("FAIL A changed file was taken".into()),
    }
    let f = fetch(&o, &dir, &t)?;
    println!("ok   The installer arrived whole");
    start(&f, &["/S"])?;
    println!("ok   The installer started");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const AT: &str = "https://github.com/obdow/motion-picture-pro/releases/download/";
    fn release(v: &str, draft: bool, early: bool) -> serde_json::Value {
        let file = format!("Motion-Picture-Pro-Setup-{v}.exe");
        serde_json::json!({ "tag_name": format!("v{v}"), "draft": draft, "prerelease": early, "body": "Text", "assets": [
            { "name": file, "size": 5, "digest": format!("sha256:{}", "AB".repeat(32)), "browser_download_url": format!("{AT}v{v}/{file}") }] })
    }
    fn find(l: &[serde_json::Value], now: &str) -> Option<String> {
        newest(&serde_json::Value::from(l).to_string(), now, AT).unwrap().map(|o| o.version)
    }
    #[test]
    fn finds_the_newest_version() {
        let l = [release("2.9.0", false, false), release("2.10.0", false, false), release("2.1.1", false, false)];
        assert_eq!(find(&l, "2.1.0").as_deref(), Some("2.10.0"));
        assert_eq!(find(&l, "2.10.0"), None);
        assert_eq!(find(&l, "3.0.0"), None);
        // Drafts never, versions for testing only for those who have one, and the finished one after them.
        let l = [release("3.0.0", true, false), release("2.2.0-beta.2", false, true), release("2.1.0", false, false)];
        assert_eq!(find(&l, "2.1.0"), None);
        assert_eq!(find(&l, "2.2.0-beta.1").as_deref(), Some("2.2.0-beta.2"));
        assert_eq!(find(&[release("2.2.0", false, false)], "2.2.0-beta.9").as_deref(), Some("2.2.0"));
    }
    #[test]
    fn ignores_what_is_not_an_installer_of_ours() {
        let mut other = release("2.5.0", false, false);
        other["assets"][0]["browser_download_url"] = "https://example.com/Motion-Picture-Pro-Setup-2.5.0.exe".into();
        let mut unchecked = release("2.5.0", false, false);
        unchecked["assets"][0]["digest"] = serde_json::Value::Null;
        let mut models = release("2.5.0", false, true);
        models["tag_name"] = "assets-1".into();
        let mut odd = release("2.5.0", false, false);
        odd["tag_name"] = "v2.5.0/../x".into();
        for r in [other, unchecked, models, odd] {
            assert_eq!(find(&[r], "2.1.0"), None);
        }
        assert!(newest("<html>", "2.1.0", AT).is_err());
    }
    #[test]
    fn notes_become_lines() {
        let l = plain("**New**\n\n- [Move](#a) and **drag** `x`\n\n**Install:** run it\n\n<!-- made by -->");
        assert_eq!(l, [(true, "New".into()), (false, "• Move and drag x".into())]);
        assert_eq!(plain("a ](b [c").len(), 1);
    }
}
