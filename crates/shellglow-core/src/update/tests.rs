// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::store::Store;
use std::collections::HashMap;
use std::sync::Mutex;

/// Answers from a list; anything not on it is a 404. Remembers what was asked.
#[derive(Default)]
struct Fake {
    answers: HashMap<String, (u16, Option<String>, Vec<u8>)>,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn answer(mut self, url: &str, status: u16, body: &[u8]) -> Self {
        self.answers.insert(url.to_string(), (status, None, body.to_vec()));
        self
    }
    fn redirect(mut self, url: &str, to: &str) -> Self {
        self.answers.insert(url.to_string(), (302, Some(to.to_string()), Vec::new()));
        self
    }
}

struct Pieces(Vec<Vec<u8>>);

impl Chunks for Pieces {
    fn next(&mut self) -> crate::fs::BoxFuture<'_, Result<Vec<u8>>> {
        let next = if self.0.is_empty() { Vec::new() } else { self.0.remove(0) };
        Box::pin(async move { Ok(next) })
    }
}

impl Web for Fake {
    fn get<'a>(
        &'a self,
        host: &'a str,
        target: &'a str,
        _accept: &'a str,
    ) -> crate::fs::BoxFuture<'a, Result<Fetched>> {
        let url = format!("https://{host}{target}");
        self.asked.lock().unwrap().push(url.clone());
        let (status, location, body) = self.answers.get(&url).cloned().unwrap_or((404, None, Vec::new()));
        let length = Some(body.len() as u64);
        // In small pieces, as from a network.
        let pieces = body.chunks(7).map(<[u8]>::to_vec).collect();
        Box::pin(async move { Ok(Fetched { status, location, length, body: Box::new(Pieces(pieces)) }) })
    }
}

const LATEST: &str = "https://api.github.com/repos/someone/shellglow/releases/latest";
const FILES: &str = "https://github.com/someone/shellglow/releases/download/v0.2.0/";

fn release(tag: &str, extra: &str) -> Vec<u8> {
    format!(
        r###"{{"tag_name":"{tag}","body":"## New\n\n- Faster **tabs**, see [the notes](https://example.test)\n","draft":false,"prerelease":false,"assets":[
            {{"name":"Shellglow-0.2.0-x64.msi","size":11,"browser_download_url":"{FILES}Shellglow-0.2.0-x64.msi"{extra}}},
            {{"name":"shellglow_0.2.0-1_arm64.deb","size":9,"browser_download_url":"{FILES}shellglow_0.2.0-1_arm64.deb"}},
            {{"name":"../evil.msi","size":1,"browser_download_url":"{FILES}evil"}},
            {{"name":"SHA256SUMS","size":10,"browser_download_url":"{FILES}SHA256SUMS"}},
            {{"name":"SHA256SUMS.sig","size":10,"browser_download_url":"{FILES}SHA256SUMS.sig"}}]}}"###
    )
    .into_bytes()
}

const MSI: &[u8] = b"an msi file";

fn sums(content: &[u8]) -> Vec<u8> {
    format!("{}  Shellglow-0.2.0-x64.msi\n{}  other.deb\n", hex(&Sha256::digest(content)), "0".repeat(64))
        .into_bytes()
}

fn updater(web: Fake, install: Install, arch: &str, key: Option<[u8; 32]>) -> (Updater, Arc<Fake>) {
    let web = Arc::new(web);
    let u = Updater::new(web.clone(), "https://github.com/someone/shellglow", "0.1.0", install)
        .unwrap()
        .with(arch, key);
    (u, web)
}

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("shellglow-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&f);
    f
}

/// The same, already there.
fn made(name: &str) -> PathBuf {
    let f = folder(name);
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

#[test]
fn the_release_key_this_build_was_made_with_is_one() {
    // Set but unreadable would turn updates off without a word: the build's own tests catch it.
    if let Some(key) = RELEASE_KEY.filter(|k| !k.trim().is_empty()) {
        assert!(release_key(key).is_ok(), "SHELLGLOW_RELEASE_KEY isn't the base64 of 32 bytes");
    }
    assert!(release_key("AAAA").is_err());
    assert!(release_key(&base64::engine::general_purpose::STANDARD.encode([1u8; 32])).is_ok());
}

#[test]
fn a_file_named_for_another_version_is_not_offered() {
    let body = String::from_utf8(release("v0.2.0", ""))
        .unwrap()
        .replace("Shellglow-0.2.0-x64.msi", "Shellglow-0.1.9-x64.msi");
    let (u, _) = updater(Fake::default().answer(LATEST, 200, body.as_bytes()), Install::Msi, "x86_64", None);
    assert_eq!(runtime().block_on(u.check()).unwrap().unwrap().file, None);
}

#[test]
fn versions_are_read_and_ordered() {
    assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
    assert_eq!(Version::parse("0.10.0"), Some(Version(0, 10, 0)));
    assert!(Version(0, 10, 0) > Version(0, 9, 9));
    for bad in ["1.2", "1.2.3.4", "1.2.3-beta", "v", "1..3", "a.b.c", "1.2.+3", "1.2.9999999999"] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
    assert_eq!(Version(1, 2, 3).to_string(), "1.2.3");
}

#[test]
fn only_github_over_https_is_reached() {
    assert!(place("https://api.github.com/repos/a/b/releases/latest").is_ok());
    assert!(place("https://objects.githubusercontent.com/x?y=1").is_ok());
    for bad in [
        "http://api.github.com/x",
        "https://example.test/x",
        "https://api.github.com.example.test/x",
        "https://api.github.com:8443/x",
        "https://user@api.github.com/x",
        "https://api.github.com/x\r\nHost: other",
        "file:///etc/passwd",
    ] {
        assert!(place(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_project_is_read_from_its_address() {
    let web: Arc<dyn Web> = Arc::new(Fake::default());
    assert!(Updater::new(web.clone(), "https://github.com/a/b.git", "0.1.0", Install::Other).is_ok());
    assert!(Updater::new(web.clone(), "a/b", "0.1.0", Install::Other).is_ok());
    for bad in ["https://github.com/a", "a/b/c", "a/../b", "https://example.test/a/b", ""] {
        assert!(Updater::new(web.clone(), bad, "0.1.0", Install::Other).is_err(), "{bad}");
    }
    assert!(Updater::new(web, "a/b", "dev", Install::Other).is_err());
}

#[test]
fn a_newer_release_is_offered_with_the_file_for_this_computer() {
    let (u, _) =
        updater(Fake::default().answer(LATEST, 200, &release("v0.2.0", "")), Install::Msi, "x86_64", None);
    let offer = runtime().block_on(u.check()).unwrap().unwrap();
    assert_eq!(offer.version, Version(0, 2, 0));
    assert_eq!(offer.file.as_ref().map(|f| f.name.as_str()), Some("Shellglow-0.2.0-x64.msi"));
    assert_eq!(
        offer.notes.to_vec(),
        vec![
            Line { kind: LineKind::Heading, text: "New".into() },
            Line { kind: LineKind::Gap, text: String::new() },
            Line { kind: LineKind::Point, text: "Faster tabs, see the notes".into() },
        ]
    );
    let (u, _) =
        updater(Fake::default().answer(LATEST, 200, &release("v0.2.0", "")), Install::Deb, "aarch64", None);
    let offer = runtime().block_on(u.check()).unwrap().unwrap();
    assert_eq!(offer.file.map(|f| f.name), Some("shellglow_0.2.0-1_arm64.deb".into()));
    // Nothing for an rpm system in this release, and nothing to install for a copy set up another way.
    for install in [Install::Rpm, Install::Other] {
        let (u, _) =
            updater(Fake::default().answer(LATEST, 200, &release("v0.2.0", "")), install, "x86_64", None);
        assert_eq!(runtime().block_on(u.check()).unwrap().unwrap().file, None);
    }
}

#[test]
fn a_mac_is_offered_the_disk_image_for_its_kind() {
    let body = format!(
        r#"{{"tag_name":"v0.2.0","body":"","draft":false,"prerelease":false,"assets":[
            {{"name":"Shellglow-0.2.0-macos-arm64.dmg","size":12,"browser_download_url":"{FILES}Shellglow-0.2.0-macos-arm64.dmg"}},
            {{"name":"Shellglow-0.2.0-macos-x86_64.dmg","size":13,"browser_download_url":"{FILES}Shellglow-0.2.0-macos-x86_64.dmg"}},
            {{"name":"Shellglow-0.2.0-x64.msi","size":11,"browser_download_url":"{FILES}Shellglow-0.2.0-x64.msi"}}]}}"#
    );
    for (arch, name) in
        [("aarch64", "Shellglow-0.2.0-macos-arm64.dmg"), ("x86_64", "Shellglow-0.2.0-macos-x86_64.dmg")]
    {
        let (u, _) = updater(Fake::default().answer(LATEST, 200, body.as_bytes()), Install::Mac, arch, None);
        let offer = runtime().block_on(u.check()).unwrap().unwrap();
        assert_eq!(offer.file.map(|f| f.name), Some(name.into()), "{arch}");
    }
    // A release made before there was a Mac app has nothing for it.
    let (u, _) =
        updater(Fake::default().answer(LATEST, 200, &release("v0.2.0", "")), Install::Mac, "aarch64", None);
    assert_eq!(runtime().block_on(u.check()).unwrap().unwrap().file, None);
}

#[test]
fn a_flatpak_is_offered_the_bundle_for_its_kind() {
    let body = format!(
        r#"{{"tag_name":"v0.2.0","body":"","draft":false,"prerelease":false,"assets":[
            {{"name":"Shellglow-0.2.0-x86_64.flatpak","size":12,"browser_download_url":"{FILES}Shellglow-0.2.0-x86_64.flatpak"}},
            {{"name":"Shellglow-0.2.0-aarch64.flatpak","size":13,"browser_download_url":"{FILES}Shellglow-0.2.0-aarch64.flatpak"}},
            {{"name":"Shellglow-0.2.0-x86_64.AppImage","size":14,"browser_download_url":"{FILES}Shellglow-0.2.0-x86_64.AppImage"}},
            {{"name":"shellglow-0.2.0-1.x86_64.rpm","size":11,"browser_download_url":"{FILES}shellglow-0.2.0-1.x86_64.rpm"}}]}}"#
    );
    for (arch, name) in
        [("aarch64", "Shellglow-0.2.0-aarch64.flatpak"), ("x86_64", "Shellglow-0.2.0-x86_64.flatpak")]
    {
        let (u, _) =
            updater(Fake::default().answer(LATEST, 200, body.as_bytes()), Install::Flatpak, arch, None);
        let offer = runtime().block_on(u.check()).unwrap().unwrap();
        assert_eq!(offer.file.map(|f| f.name), Some(name.into()), "{arch}");
    }
    // A release made before there was a Flatpak has nothing for it.
    let (u, _) = updater(
        Fake::default().answer(LATEST, 200, &release("v0.2.0", "")),
        Install::Flatpak,
        "x86_64",
        None,
    );
    assert_eq!(runtime().block_on(u.check()).unwrap().unwrap().file, None);
}

#[test]
fn the_same_an_older_a_test_or_no_release_is_not_offered() {
    for body in [
        release("v0.1.0", ""),
        release("v0.0.9", ""),
        release("v0.2.0-rc1", ""),
        String::from_utf8(release("v0.2.0", ""))
            .unwrap()
            .replace(r#""prerelease":false"#, r#""prerelease":true"#)
            .into_bytes(),
    ] {
        let (u, _) = updater(Fake::default().answer(LATEST, 200, &body), Install::Msi, "x86_64", None);
        assert_eq!(runtime().block_on(u.check()).unwrap(), None);
    }
    let (u, _) = updater(Fake::default(), Install::Msi, "x86_64", None);
    assert_eq!(runtime().block_on(u.check()).unwrap(), None);
    let (u, _) = updater(Fake::default().answer(LATEST, 500, b""), Install::Msi, "x86_64", None);
    assert!(runtime().block_on(u.check()).is_err());
    let (u, _) = updater(Fake::default().answer(LATEST, 200, b"not json"), Install::Msi, "x86_64", None);
    assert!(runtime().block_on(u.check()).is_err());
}

fn ready(extra: &str, msi: &[u8], list: &[u8]) -> Fake {
    Fake::default()
        .answer(LATEST, 200, &release("v0.2.0", extra))
        .redirect(
            &format!("{FILES}Shellglow-0.2.0-x64.msi"),
            "https://objects.githubusercontent.com/msi?sig=1",
        )
        .answer("https://objects.githubusercontent.com/msi?sig=1", 200, msi)
        .answer(&format!("{FILES}SHA256SUMS"), 200, list)
}

#[test]
fn a_file_is_kept_only_when_it_is_the_one_the_release_lists() {
    let rt = runtime();
    let to = folder("good");
    let (u, web) = updater(ready("", MSI, &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    let seen = Mutex::new(Vec::new());
    let got = rt
        .block_on(u.download(&offer, &to, &|a, b| seen.lock().unwrap().push((a, b)), &Cancel::new()))
        .unwrap();
    let path = got.path.clone();
    assert_eq!(got.sha256, hex(&Sha256::digest(MSI)));
    // Checked again before installing: the same file passes, a changed one is refused.
    rt.block_on(unchanged(&path, &got.sha256)).unwrap();
    std::fs::write(&path, b"evil bytes!").unwrap();
    assert!(matches!(rt.block_on(unchanged(&path, &got.sha256)), Err(Error::Denied(_))));
    std::fs::write(&path, MSI).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), MSI);
    assert_eq!(path.file_name().unwrap(), "Shellglow-0.2.0-x64.msi");
    assert_eq!(seen.lock().unwrap().last(), Some(&(11, 11)));
    assert!(!to.join("Shellglow-0.2.0-x64.msi.part").exists());
    assert!(
        web.asked.lock().unwrap().iter().any(|u| u.starts_with("https://objects.githubusercontent.com/"))
    );
    // Asked again, the file already there is used.
    let asked = web.asked.lock().unwrap().len();
    rt.block_on(u.download(&offer, &to, &|_, _| {}, &Cancel::new())).unwrap();
    assert!(!web.asked.lock().unwrap().iter().skip(asked).any(|u| u.contains("objects.githubusercontent")));

    // Another file than the listed one is removed.
    let to = folder("bad");
    let (u, _) = updater(ready("", b"evil bytes!", &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(matches!(
        rt.block_on(u.download(&offer, &to, &|_, _| {}, &Cancel::new())),
        Err(Error::Denied(_))
    ));
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0, "nothing is left behind");

    // GitHub's own digest has to agree with the list.
    let (u, _) = updater(ready(r#","digest":"sha256:00ff""#, MSI, &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(matches!(
        rt.block_on(u.download(&offer, &folder("digest"), &|_, _| {}, &Cancel::new())),
        Err(Error::Denied(_))
    ));
    let digest = format!(r#","digest":"sha256:{}""#, hex(&Sha256::digest(MSI)));
    let (u, _) = updater(ready(&digest, MSI, &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(rt.block_on(u.download(&offer, &folder("digest-ok"), &|_, _| {}, &Cancel::new())).is_ok());

    // No list, or a list without the file: nothing is downloaded.
    let (u, _) = updater(ready("", MSI, b"nothing here\n"), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(matches!(
        rt.block_on(u.download(&offer, &folder("unlisted"), &|_, _| {}, &Cancel::new())),
        Err(Error::Denied(_))
    ));
    for f in ["good", "bad", "digest", "digest-ok", "unlisted"] {
        let _ = std::fs::remove_dir_all(folder(f));
    }
}

#[test]
fn a_file_longer_than_the_release_says_or_one_sent_elsewhere_is_refused() {
    let rt = runtime();
    let (u, _) = updater(ready("", b"an msi file and more", &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    let to = folder("long");
    assert!(rt.block_on(u.download(&offer, &to, &|_, _| {}, &Cancel::new())).is_err());
    assert!(!to.join("Shellglow-0.2.0-x64.msi.part").exists());
    let web = Fake::default()
        .answer(LATEST, 200, &release("v0.2.0", ""))
        .redirect(&format!("{FILES}Shellglow-0.2.0-x64.msi"), "https://example.test/msi")
        .answer("https://example.test/msi", 200, MSI)
        .answer(&format!("{FILES}SHA256SUMS"), 200, &sums(MSI));
    let (u, web) = updater(web, Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(matches!(
        rt.block_on(u.download(&offer, &folder("elsewhere"), &|_, _| {}, &Cancel::new())),
        Err(Error::Denied(_))
    ));
    assert!(!web.asked.lock().unwrap().iter().any(|u| u.contains("example.test")));
    let _ = std::fs::remove_dir_all(to);
    let _ = std::fs::remove_dir_all(folder("elsewhere"));
}

#[test]
fn with_a_release_key_the_list_has_to_be_signed_by_it() {
    use base64::engine::general_purpose::STANDARD;
    use ring::signature::KeyPair as _;
    let rt = runtime();
    let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let key: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
    let list = sums(MSI);
    let signed = STANDARD.encode(pair.sign(&list).as_ref());
    let web = ready("", MSI, &list).answer(&format!("{FILES}SHA256SUMS.sig"), 200, signed.as_bytes());
    let (u, _) = updater(web, Install::Msi, "x86_64", Some(key));
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(rt.block_on(u.download(&offer, &folder("signed"), &|_, _| {}, &Cancel::new())).is_ok());

    let other = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    for signature in [STANDARD.encode(other.sign(&list).as_ref()), "not base64!".into(), String::new()] {
        let web = ready("", MSI, &list).answer(&format!("{FILES}SHA256SUMS.sig"), 200, signature.as_bytes());
        let (u, _) = updater(web, Install::Msi, "x86_64", Some(key));
        let offer = rt.block_on(u.check()).unwrap().unwrap();
        let to = folder("forged");
        assert!(matches!(
            rt.block_on(u.download(&offer, &to, &|_, _| {}, &Cancel::new())),
            Err(Error::Denied(_))
        ));
        assert!(!to.exists(), "nothing is fetched before the list checks out");
    }
    // Without the signature file at all.
    let (u, _) = updater(ready("", MSI, &list), Install::Msi, "x86_64", Some(key));
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    assert!(rt.block_on(u.download(&offer, &folder("unsigned"), &|_, _| {}, &Cancel::new())).is_err());
    let _ = std::fs::remove_dir_all(folder("signed"));
}

#[test]
fn a_cancelled_download_leaves_nothing() {
    let rt = runtime();
    let (u, _) = updater(ready("", MSI, &sums(MSI)), Install::Msi, "x86_64", None);
    let offer = rt.block_on(u.check()).unwrap().unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    let to = folder("cancel");
    assert!(matches!(rt.block_on(u.download(&offer, &to, &|_, _| {}, &cancel)), Err(Error::Cancelled)));
    assert!(!to.join("Shellglow-0.2.0-x64.msi").exists());
    let _ = std::fs::remove_dir_all(to);
}

#[test]
fn release_notes_become_plain_lines() {
    let lines = notes(
        "\n\n# Shellglow 0.2\n\nIntro with `code` and ![shot](x.png) and <b>bold</b>.\n\n\n* One\n+ Two [link](https://a.test) <https://b.test>\n```\nlet x = 1;\n```\n\n",
    );
    let kinds: Vec<_> = lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        [
            LineKind::Heading,
            LineKind::Gap,
            LineKind::Text,
            LineKind::Gap,
            LineKind::Point,
            LineKind::Point,
            LineKind::Text
        ]
    );
    assert_eq!(lines[2].text, "Intro with code and  and bold.");
    assert_eq!(lines[5].text, "Two link https://b.test");
    assert_eq!(lines[6].text, "let x = 1;");
    assert!(notes(&"- a\n".repeat(1000)).len() <= MAX_NOTES);
    assert!(notes(&"x".repeat(5000))[0].text.chars().count() <= MAX_NOTE);
    assert_eq!(notes("a\u{1b}[31mb"), vec![Line { kind: LineKind::Text, text: "a[31mb".into() }]);
}

#[test]
fn how_this_copy_was_installed_decides_the_installer() {
    let none = |_: &Path| false;
    let all = |_: &Path| true;
    let no_var = |_: &str| None;
    if cfg!(windows) {
        let pf = |name: &str| (name == "ProgramFiles").then(|| r"C:\Program Files".into());
        assert_eq!(
            Install::find(Path::new(r"C:\Program Files\Shellglow\shellglow.exe"), &none, &pf),
            Install::Msi
        );
        assert_eq!(Install::find(Path::new(r"C:\Users\a\shellglow.exe"), &none, &pf), Install::Other);
        // The folder of a copy installed for one person (ADR 0034).
        let both = |name: &str| match name {
            "ProgramFiles" => Some(r"C:\Program Files".into()),
            "LOCALAPPDATA" => Some(r"C:\Users\a\AppData\Local".into()),
            _ => None,
        };
        assert_eq!(
            Install::find(
                Path::new(r"C:\Users\a\AppData\Local\Programs\Shellglow\shellglow.exe"),
                &none,
                &both
            ),
            Install::MsiUser
        );
        assert_eq!(
            Install::find(Path::new(r"C:\Users\a\AppData\Local\Programs\Other\shellglow.exe"), &none, &both),
            Install::Other
        );
        assert_eq!(
            Install::find(Path::new(r"C:\Program Files\Shellglow\shellglow.exe"), &none, &both),
            Install::Msi
        );
        // Started through a path written in other letters, it is still the installed copy.
        assert_eq!(
            Install::find(Path::new(r"c:\PROGRAM FILES\Shellglow\shellglow.exe"), &none, &pf),
            Install::Msi
        );
        assert_eq!(
            Install::find(Path::new(r"C:\Program Files (x86)\Shellglow\shellglow.exe"), &none, &pf),
            Install::Other
        );
        assert_eq!(
            Install::find(Path::new(r"C:\Program Files\Shellglow\shellglow.exe"), &none, &no_var),
            Install::Other
        );
    } else if cfg!(target_os = "macos") {
        // Wherever the app is, its disk image is what replaces it.
        for exe in
            ["/Applications/Shellglow.app/Contents/MacOS/shellglow", "/usr/bin/shellglow", "/tmp/shellglow"]
        {
            assert_eq!(Install::find(Path::new(exe), &all, &no_var), Install::Mac, "{exe}");
        }
    } else {
        let dpkg = |p: &Path| p == Path::new("/var/lib/dpkg/info/shellglow.list");
        let dnf = |p: &Path| p == Path::new("/usr/bin/dnf") || p == Path::new("/var/lib/rpm");
        let dnf_alone = |p: &Path| p == Path::new("/usr/bin/dnf");
        let atomic = |p: &Path| dnf(p) || p == Path::new("/run/ostree-booted");
        assert_eq!(Install::find(Path::new("/usr/bin/shellglow"), &dpkg, &no_var), Install::Deb);
        assert_eq!(Install::find(Path::new("/usr/bin/shellglow"), &dnf, &no_var), Install::Rpm);
        assert_eq!(
            Install::find(Path::new("/usr/bin/shellglow"), &dnf_alone, &no_var),
            Install::Other,
            "dnf without rpm's database"
        );
        assert_eq!(Install::find(Path::new("/usr/bin/shellglow"), &atomic, &no_var), Install::Other);
        assert_eq!(Install::find(Path::new("/usr/bin/shellglow"), &none, &no_var), Install::Other);
        assert_eq!(Install::find(Path::new("/home/a/shellglow"), &all, &no_var), Install::Other);
        // A Flatpak's programs are under /app, and only a sandbox has /.flatpak-info.
        let flatpak = |p: &Path| p == Path::new("/.flatpak-info");
        assert_eq!(Install::find(Path::new("/app/bin/shellglow"), &flatpak, &no_var), Install::Flatpak);
        assert_eq!(Install::find(Path::new("/app/bin/shellglow"), &none, &no_var), Install::Other);
        assert_eq!(Install::find(Path::new("/usr/bin/shellglow"), &flatpak, &no_var), Install::Other);
    }
    let file = Path::new("/tmp/x.deb");
    let (program, args) = installer(Install::Deb, file, &all).unwrap();
    assert_eq!(program, PathBuf::from("/usr/bin/pkexec"));
    assert_eq!(args.last().map(|a| a.to_string_lossy().into_owned()), Some("/tmp/x.deb".into()));
    let only_zypper = |p: &Path| p != Path::new("/usr/bin/dnf");
    let (_, args) = installer(Install::Rpm, file, &only_zypper).unwrap();
    assert!(args.iter().any(|a| a == "/usr/bin/zypper"));
    assert_eq!(installer(Install::Deb, file, &none), None, "without pkexec it can't be installed from here");
    assert_eq!(installer(Install::Other, file, &all), None);
    assert_eq!(installer(Install::Mac, file, &all), None, "the person drags the new app over the old one");
    assert_eq!(
        installer(Install::Flatpak, file, &all),
        None,
        "the person installs the bundle as they did this one"
    );
    let (program, args) = installer(Install::Msi, Path::new(r"C:\x.msi"), &none).unwrap();
    assert!(program.ends_with("msiexec.exe"));
    assert_eq!(args.first().map(|a| a.to_string_lossy().into_owned()), Some("/i".into()));
}

#[test]
fn the_windows_installer_keeps_the_scope_it_replaces() {
    let words = |install| -> Vec<String> {
        let (_, args) =
            installer(install, Path::new(r"C:\d\Shellglow-0.4.0-x64.msi"), &|_: &Path| false).unwrap();
        args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    };
    assert_eq!(
        words(Install::MsiUser),
        [
            "/i",
            r"C:\d\Shellglow-0.4.0-x64.msi",
            "ALLUSERS=2",
            "MSIINSTALLPERUSER=1",
            "/passive",
            "/norestart"
        ]
    );
    assert_eq!(
        words(Install::Msi),
        ["/i", r"C:\d\Shellglow-0.4.0-x64.msi", "ALLUSERS=1", "/passive", "/norestart"]
    );
}

/// The files a release publishes, as scripts/release/assets.py lists them (its tests check this file); with the
/// installers under 0.3.1's names too.
const RELEASE_FILES: &str = include_str!("../../../../tests/fixtures/release/files-0.4.0.txt");

fn release_of(names: &[&str]) -> Vec<u8> {
    let files: Vec<String> = names
        .iter()
        .map(|n| format!(r#"{{"name":"{n}","size":11,"browser_download_url":"https://github.com/someone/shellglow/releases/download/v0.4.0/{n}"}}"#))
        .collect();
    format!(
        r#"{{"tag_name":"v0.4.0","body":"","draft":false,"prerelease":false,"assets":[{}]}}"#,
        files.join(",")
    )
    .into_bytes()
}

/// What 0.3.1 takes from a release, word for word (its `Install::suffix` and the choice in `Updater::check`):
/// the copies people have installed choose this way, whatever this version does.
fn chosen_by_0_3_1(per_user: bool, arch: &str, names: &[&str], version: &str) -> Option<String> {
    let end = match (per_user, arch) {
        (false, "x86_64") => "-x64.msi",
        (false, "aarch64") => "-arm64.msi",
        (true, "x86_64") => "-x64-user.msi",
        (true, "aarch64") => "-arm64-user.msi",
        _ => return None,
    };
    names
        .iter()
        .find(|n| safe_name(n) && n.to_ascii_lowercase().ends_with(end) && n.contains(version))
        .map(|n| (*n).to_string())
}

#[test]
fn each_windows_copy_finds_its_installer_in_a_release() {
    let with_old_names: Vec<&str> = RELEASE_FILES.lines().collect();
    let without: Vec<&str> = with_old_names.iter().copied().filter(|n| !n.ends_with("-user.msi")).collect();
    assert_eq!(with_old_names.len(), without.len() + 2);
    for (arch, name) in [("x86_64", "x64"), ("aarch64", "arm64")] {
        let unified = format!("Shellglow-0.4.0-{name}.msi");
        // This version, for one person or for everyone: the one installer, with or without the old names.
        for names in [&with_old_names, &without] {
            for install in [Install::MsiUser, Install::Msi] {
                let (u, _) =
                    updater(Fake::default().answer(LATEST, 200, &release_of(names)), install, arch, None);
                let offer = runtime().block_on(u.check()).unwrap().unwrap();
                assert_eq!(offer.file.map(|f| f.name), Some(unified.clone()), "{install:?} {arch}");
            }
        }
        // 0.3.1 for one person: the copy under its old name, which is the same installer, while a release has
        // one; nothing once it doesn't (ADR 0034).
        assert_eq!(
            chosen_by_0_3_1(true, arch, &with_old_names, "0.4.0"),
            Some(format!("Shellglow-0.4.0-{name}-user.msi"))
        );
        assert_eq!(chosen_by_0_3_1(true, arch, &without, "0.4.0"), None);
        // 0.3.1 for everyone is updated by whoever looks after the computer, but would take the one installer.
        assert_eq!(chosen_by_0_3_1(false, arch, &without, "0.4.0"), Some(unified));
    }
}

#[test]
fn what_the_windows_installer_answered_is_told() {
    assert_eq!(installer_said(0), None);
    assert_eq!(installer_said(1602), None, "the person said no");
    assert_eq!(installer_said(3010), Some(InstallerSaid::Restart));
    assert_eq!(installer_said(1641), Some(InstallerSaid::Restart));
    assert_eq!(installer_said(1618), Some(InstallerSaid::Busy));
    assert_eq!(installer_said(1603), Some(InstallerSaid::Failed(1603)));
}

#[test]
fn an_update_refused_for_want_of_the_runtime_is_told() {
    assert_eq!(installer_told("1603 14.53 x64\n"), Some(needs(53)));
    assert_eq!(installer_told("1603 14.53 ARM64\n"), Some(needs_for(53, Runtime::Arm64)));
    // The first and the last a program can carry: one byte in its header, and never 0.
    assert_eq!(installer_told("1603 14.1 x64\n"), Some(needs(1)));
    assert_eq!(installer_told("1603 14.255 x64\n"), Some(needs(255)));
    // As copies up to 0.3.1 write it.
    assert_eq!(installer_told("1603"), Some(InstallerSaid::Failed(1603)));
    assert_eq!(installer_told("3010\n"), Some(InstallerSaid::Restart));
    assert_eq!(installer_told("0"), None);
    // Anything else after the exit code says nothing: cut short, with more behind it, or never written like that.
    for damaged in [
        "1603 14.53 x64",
        "1603 14.5 incomplete",
        "1603 14.53 x64\n1603 14.54 x64\n",
        "1603 14.53 x64 \n",
        "1603  14.53 x64\n",
        "1603 14.53  x64\n",
        "1603 15.0 x64\n",
        "1603 14.053 x64\n",
        "1603 14.+53 x64\n",
        "1603 14.0 x64\n",
        "1603 14.256 x64\n",
        "1603 14.999 x64\n",
        "1603 14.99999 x64\n",
        "1603 14 x64\n",
        "1603 soon\n",
        // Which processor it is for isn't guessed.
        "1603 14.53\n",
        "1603 14.53 \n",
        "1603 14.53 X64\n",
        "1603 14.53 arm64\n",
        "1603 14.53 x86\n",
        "1603 14.53 https://example.invalid/\n",
    ] {
        assert_eq!(installer_told(damaged), Some(InstallerSaid::Failed(1603)), "{damaged:?}");
    }
    assert_eq!(installer_told("1618 14.53 x64\n"), Some(InstallerSaid::Busy));
    assert_eq!(installer_told("0 14.53 x64\n"), None);
    assert_eq!(installer_told(""), None);
    assert_eq!(installer_told("later"), None);
}

/// What the installer says when it refuses for want of the runtime, in its own words, for this processor.
fn refusal(minor: u16) -> String {
    refusal_for(minor, Runtime::X64)
}

fn refusal_for(minor: u16, runtime: Runtime) -> String {
    let words = include_str!("../../../../packaging/windows/runtime.wxl");
    let (_, said) = words.split_once(r#"Id="RefuseRuntime" Value=""#).unwrap();
    let said = said
        .split_once('"')
        .unwrap()
        .0
        .replace("[SHELLGLOW_RUNTIME_ARCH]", runtime.name())
        .replace("[SHELLGLOW_RUNTIME_NEEDED]", &format!("14.{minor}"))
        .replace("[RuntimeFound]", "v14.44.35211.00")
        .replace("[RuntimeAddress]", runtime.address());
    assert!(!said.contains('['), "the installer fills in something new: {said}");
    said
}

/// A log of its errors, as Windows Installer writes it.
fn error_log(lines: &[&str]) -> Vec<u8> {
    let started = "=== Logging started: 27/12/2026  00:20:32 ===";
    let stopped = "=== Logging stopped: 27/12/2026  00:20:33 ===";
    let text: String =
        [started].iter().chain(lines).chain(&[stopped]).map(|line| format!("{line}\r\n")).collect();
    format!("\u{feff}{text}").encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn the_runtime_wanted_is_read_from_the_installers_errors() {
    let said = refusal(53);
    let other = "Error 1925. You do not have sufficient privileges";
    let x64 = |minor: u16| Some((minor, Runtime::X64));
    assert_eq!(runtime_wanted(&error_log(&[&said])), x64(53));
    assert_eq!(runtime_wanted(&error_log(&[other, &said, &said])), x64(53));
    assert_eq!(runtime_wanted(&error_log(&[&said.replace("v14.44.35211.00", "none")])), x64(53));
    assert_eq!(runtime_wanted(&error_log(&[&refusal(1)])), x64(1));
    assert_eq!(runtime_wanted(&error_log(&[&refusal(255)])), x64(255));
    // The package says which processor it is for, whatever this program was built for.
    let arm64 = refusal_for(53, Runtime::Arm64);
    assert_eq!(runtime_wanted(&error_log(&[&arm64])), Some((53, Runtime::Arm64)));
    assert_eq!(runtime_wanted(&error_log(&[&said, &arm64])), None, "two that differ");
    // Not that line, or not the whole of it.
    for wrong in [
        other.to_string(),
        said.replace("14.53", "soon"),
        said.replace("14.53", "14.053"),
        said.replace("14.53", "15.53"),
        said.replace("14.53", "14.53.1"),
        refusal(0),
        refusal(256),
        refusal(999),
        // One processor's name with the other's address, or neither.
        said.replace("(x64)", "(ARM64)"),
        arm64.replace("(ARM64)", "(x64)"),
        said.replace("(x64)", "(x86)"),
        said.replace(Runtime::X64.address(), "https://example.invalid/"),
        said.replace(" or later. ", " or\r\nlater. "),
        said.chars().take(100).collect(),
        format!("{said} And more."),
        format!("Before it: {said}"),
    ] {
        assert_eq!(runtime_wanted(&error_log(&[&wrong])), None, "{wrong}");
    }
    assert_eq!(runtime_wanted(&error_log(&[&said, &refusal(54)])), None, "two that differ");
    // Damaged: half a letter at the end, half of a pair in the middle, or not UTF-16 at all.
    let whole = error_log(&[&said]);
    assert_eq!(runtime_wanted(whole.split_last().unwrap().1), None);
    assert_eq!(runtime_wanted(&[whole.as_slice(), &[0x00, 0xD8, 0x41, 0x00]].concat()), None);
    assert_eq!(runtime_wanted(said.as_bytes()), None);
    assert_eq!(runtime_wanted(b""), None);
}

/// Runs a program in the installer's place, which ends with `code` after it has written `errors` where it was asked to.
#[cfg(windows)]
fn answered(folder: &Path, attempt: &str, errors: Option<&[u8]>, code: i32) -> std::io::Result<()> {
    let stand_in = folder.join(format!("stand-in-{attempt}.cmd"));
    let write = errors.map_or(String::new(), |log| {
        std::fs::write(folder.join(format!("said-{attempt}.log")), log).unwrap();
        // As msiexec: the option comes first, then the file.
        format!("if /i \"%~1\"==\"/le\" copy /y \"%~dp0said-{attempt}.log\" \"%~2\" >nul\r\n")
    });
    std::fs::write(&stand_in, format!("@echo off\r\n{write}exit {code}\r\n")).unwrap();
    run_installer(std::process::Command::new(&stand_in), folder, attempt)
}

/// A new profile's attempts, what they are kept in, and its folder for updates.
fn attempts(name: &str) -> (Attempts, Store, PathBuf) {
    let (store, folder) = (Store::memory().unwrap(), made(name));
    (Attempts::new(store.clone(), folder.clone()), store, folder)
}

/// When a window looks at them, in the tests: a little after they began.
const NOW: u64 = 1_800_000_000;
const DAY: u64 = 24 * 60 * 60;

/// What a window of that profile tells the person now, in turn.
fn told(attempts: &Attempts) -> Vec<InstallerSaid> {
    let mut all = Vec::new();
    while let Some(answer) = attempts.next(NOW).unwrap() {
        attempts.done(&answer).unwrap();
        all.extend(answer.said);
    }
    all
}

/// How many attempts still wait to be told.
fn on_record(store: &Store) -> usize {
    store.settings_under("updates.attempt.").unwrap().len()
}

/// The installer stopped for want of this version of Microsoft's runtime.
fn needs(minor: u16) -> InstallerSaid {
    needs_for(minor, Runtime::X64)
}

fn needs_for(minor: u16, runtime: Runtime) -> InstallerSaid {
    InstallerSaid::Runtime { major: 14, minor, runtime }
}

/// The two packages Microsoft offers, and no other address.
#[test]
fn each_processor_has_its_own_of_microsofts_packages() {
    assert_eq!(Runtime::X64.address(), "https://aka.ms/vc14/vc_redist.x64.exe");
    assert_eq!(Runtime::Arm64.address(), "https://aka.ms/vc14/vc_redist.arm64.exe");
    for runtime in Runtime::ALL {
        assert_eq!(Runtime::named(runtime.name()), Some(runtime));
    }
    for other in ["", "X64", "arm64", "x64 ", "x86", "https://aka.ms/vc14/vc_redist.x64.exe"] {
        assert_eq!(Runtime::named(other), None, "{other:?}");
    }
}

#[cfg(windows)]
#[test]
fn what_the_installer_answers_is_told() {
    let (attempts, store, folder) = attempts("installer-answer");
    let log = error_log(&[&refusal(53)]);
    for (errors, code, said) in [
        (Some(log.as_slice()), 1603, Some(needs(53))),
        // The next attempt stops for another reason and writes nothing: what the first one said isn't its answer.
        (None, 1603, Some(InstallerSaid::Failed(1603))),
        // The words count only with the exit code they belong to.
        (Some(log.as_slice()), 1618, Some(InstallerSaid::Busy)),
        (Some(log.as_slice()), 0, None),
        // Damaged errors leave the exit code.
        (log.split_last().map(|(_, rest)| rest), 1603, Some(InstallerSaid::Failed(1603))),
    ] {
        let attempt = attempts.begin(NOW).unwrap();
        answered(&folder, &attempt, errors, code).unwrap();
        if said == Some(needs(53)) {
            assert_eq!(
                std::fs::read_to_string(folder.join(result_of(&attempt))).unwrap(),
                "1603 14.53 x64\n"
            );
        }
        assert_eq!(told(&attempts), said.into_iter().collect::<Vec<_>>(), "{code}");
        assert!(!folder.join(result_of(&attempt)).exists());
    }
    // An installer that can't be started at all.
    let attempt = attempts.begin(NOW).unwrap();
    run_installer(std::process::Command::new(folder.join("nowhere.exe")), &folder, &attempt).unwrap();
    assert_eq!(told(&attempts), [InstallerSaid::Failed(-1)]);
    assert_eq!(on_record(&store), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

/// On an ARM64 computer, copies for either processor can share a profile, and each needs its own of Microsoft's packages.
#[cfg(windows)]
#[test]
fn a_refusal_keeps_the_processor_its_package_is_for() {
    let (attempts, _, folder) = attempts("installer-processor");
    for (runtime, left) in [(Runtime::X64, "1603 14.53 x64\n"), (Runtime::Arm64, "1603 14.53 ARM64\n")] {
        let attempt = attempts.begin(NOW).unwrap();
        answered(&folder, &attempt, Some(&error_log(&[&refusal_for(53, runtime)])), 1603).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(result_of(&attempt))).unwrap(), left);
        assert_eq!(told(&attempts), [needs_for(53, runtime)]);
        // The next one fails for a reason of its own.
        answered(&folder, &attempts.begin(NOW).unwrap(), None, 1603).unwrap();
        assert_eq!(told(&attempts), [InstallerSaid::Failed(1603)]);
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// The answer can't be written, under either name: that is an error, and nothing is told, not even what is there from
/// earlier attempts, now or later.
#[cfg(windows)]
#[test]
fn an_answer_that_cannot_be_left_is_not_told() {
    let (attempts, store, folder) = attempts("installer-unwritten");
    let log = error_log(&[&refusal(53)]);
    let earlier = attempts.begin(NOW).unwrap();
    assert_eq!(told(&attempts), []);
    attempts.forget(&earlier).unwrap();
    answered(&folder, &earlier, Some(&error_log(&[&refusal(51)])), 1603).unwrap();
    std::fs::write(folder.join(INSTALLER_RESULT), "1603").unwrap();
    let part = |attempt: &str| folder.join(format!("{}.part", result_of(attempt)));
    let (one, other) = (attempts.begin(NOW).unwrap(), attempts.begin(NOW).unwrap());
    std::fs::create_dir(part(&one)).unwrap();
    assert!(answered(&folder, &one, Some(&log), 1603).is_err());
    std::fs::create_dir_all(folder.join(result_of(&other)).join("in the way")).unwrap();
    assert!(answered(&folder, &other, Some(&log), 1603).is_err());
    assert!(!part(&other).exists(), "no half of it stays");
    assert_eq!(told(&attempts), []);
    std::fs::remove_dir(part(&one)).unwrap();
    std::fs::remove_dir_all(folder.join(result_of(&other))).unwrap();
    assert_eq!(told(&attempts), [], "nothing is in the way any more");
    // They don't wait for ever.
    assert_eq!(on_record(&store), 2);
    assert_eq!(attempts.next(NOW + DAY).unwrap(), None);
    assert_eq!(on_record(&store), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(windows)]
#[test]
fn two_attempts_at_once_keep_their_answers_apart() {
    let (attempts, _, folder) = attempts("installer-twice");
    let both = [(attempts.begin(NOW - 2).unwrap(), 53), (attempts.begin(NOW - 1).unwrap(), 54)];
    std::thread::scope(|s| {
        for (attempt, minor) in &both {
            let folder = &folder;
            s.spawn(move || {
                answered(folder, attempt, Some(&error_log(&[&refusal(*minor)])), 1603).unwrap();
            });
        }
    });
    assert_eq!(told(&attempts), [needs(53), needs(54)]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Another program may hold a file so that it can be read, and neither removed nor replaced.
#[cfg(windows)]
#[test]
fn an_answer_that_cannot_be_removed_is_never_told_for_a_later_attempt() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (attempts, store, folder) = attempts("installer-held");
    let first = attempts.begin(NOW).unwrap();
    answered(&folder, &first, Some(&error_log(&[&refusal(51)])), 1603).unwrap();
    std::fs::write(folder.join(INSTALLER_RESULT), "1603").unwrap();
    // The answers of two earlier attempts, one of them by a copy up to 0.3.1.
    let held = [result_of(&first), INSTALLER_RESULT.to_string()].map(|name| {
        let file = folder.join(name);
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 /* others may read it, no more */)
            .open(&file)
            .unwrap();
        assert!(std::fs::remove_file(&file).is_err(), "it can still be removed");
        held
    });
    assert_eq!(told(&attempts), [needs(51)], "its own attempt is told it, once");
    assert!(folder.join(result_of(&first)).exists());
    let second = attempts.begin(NOW).unwrap();
    answered(&folder, &second, Some(&error_log(&[&refusal(53)])), 1603).unwrap();
    // The answer of this one can't be left at all.
    let third = attempts.begin(NOW).unwrap();
    std::fs::create_dir_all(folder.join(result_of(&third)).join("in the way")).unwrap();
    assert!(answered(&folder, &third, Some(&error_log(&[&refusal(54)])), 1603).is_err());
    assert_eq!(told(&attempts), [needs(53)], "while they are held");
    drop(held);
    assert_eq!(told(&attempts), [], "once they are let go");
    // The same for the one without a name, when it was told and there was no other attempt.
    let (alone, file) =
        (Attempts::new(Store::memory().unwrap(), folder.clone()), folder.join(INSTALLER_RESULT));
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
    assert_eq!(told(&alone), [InstallerSaid::Failed(1603)]);
    drop(held);
    assert!(file.exists());
    assert_eq!(told(&alone), []);
    assert_eq!(on_record(&store), 1, "the third waits until a day has gone");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_installers_answer_is_read_from_the_start_of_its_file_alone() {
    let (attempts, _, folder) = attempts("installer-long");
    let leave = |text: &[u8]| {
        std::fs::write(folder.join(result_of(&attempts.begin(NOW).unwrap())), text).unwrap();
        told(&attempts)
    };
    let long = format!("1603 14.53 x64\n{}", "x".repeat(1024 * 1024));
    assert_eq!(leave(long.as_bytes()), [InstallerSaid::Failed(1603)]);
    assert_eq!(leave(b"1603 \xff\xfe"), [InstallerSaid::Failed(1603)]);
    assert_eq!(leave(b""), []);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A copy up to 0.3.1 runs the installer of a later one and leaves the exit code alone. It has no name for the attempt.
#[test]
fn the_exit_code_an_older_copy_left_is_told() {
    let folder = made("installer-older");
    let old = folder.join(INSTALLER_RESULT);
    for (left, said) in [
        ("3010", Some(InstallerSaid::Restart)),
        ("1603", Some(InstallerSaid::Failed(1603))),
        ("0", None),
        // It never wrote more than that.
        ("1603 14.51 x64\n", None),
        ("", None),
    ] {
        std::fs::write(&old, left).unwrap();
        let named = Attempts::new(Store::memory().unwrap(), folder.clone());
        named.begin(NOW).unwrap();
        assert_eq!(told(&named), [], "another attempt's: {left:?}");
        let attempts = Attempts::new(Store::memory().unwrap(), folder.clone());
        assert_eq!(told(&attempts), said.into_iter().collect::<Vec<_>>(), "{left:?}");
        assert_eq!(told(&attempts), [], "once: {left:?}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_attempt_keeps_what_it_needs_until_it_was_told() {
    let (attempts, store, folder) = attempts("attempt-waits");
    let names = || {
        let mut all: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    };
    let leave = |name: &str| std::fs::write(folder.join(name), "x").unwrap();
    let attempt = attempts.begin(NOW).unwrap();
    let all = [errors_of(&attempt), "Shellglow-9.0.0-x64.msi".into(), helper_of(&attempt)];
    for name in &all {
        leave(name);
    }
    // Opened before the installer ended, more than once: it may not even have opened the download yet.
    for _ in 0..2 {
        assert_eq!(attempts.next(NOW).unwrap(), None);
        attempts.clear().unwrap();
        let mut there = names();
        there.sort_by_key(|name| all.iter().position(|a| a == name));
        assert_eq!(there, all);
    }
    std::fs::write(folder.join(result_of(&attempt)), "1603 14.53 x64\n").unwrap();
    let answer = attempts.next(NOW).unwrap().unwrap();
    assert_eq!(answer.said, Some(needs(53)));
    assert!(answer.installed_nothing(&attempt) && !answer.installed_nothing("another"));
    // Not told yet, so the answer stays, and nothing else.
    leave(&result_of("0123456789abcdef"));
    attempts.clear().unwrap();
    assert_eq!(names(), [result_of(&attempt)]);
    assert_eq!(attempts.next(NOW).unwrap(), Some(answer.clone()), "whoever asks next is given the same");
    attempts.done(&answer).unwrap();
    assert_eq!((attempts.next(NOW).unwrap(), on_record(&store)), (None, 0));
    attempts.clear().unwrap();
    assert!(!folder.exists());
}

#[test]
fn telling_one_answer_leaves_the_others() {
    let (attempts, store, folder) = attempts("attempts-apart");
    let first = attempts.begin(NOW - 2).unwrap();
    let second = attempts.begin(NOW - 1).unwrap();
    // The later one ends first.
    std::fs::write(folder.join(result_of(&second)), "1618").unwrap();
    std::fs::write(folder.join(errors_of(&first)), "x").unwrap();
    assert_eq!(told(&attempts), [InstallerSaid::Busy]);
    attempts.clear().unwrap();
    assert!(folder.join(errors_of(&first)).exists(), "the first is still at work");
    std::fs::write(folder.join(result_of(&first)), "1603 14.53 x64\n").unwrap();
    // An attempt that couldn't be started is no matter to it either.
    let third = attempts.begin(NOW).unwrap();
    attempts.forget(&third).unwrap();
    assert_eq!(told(&attempts), [needs(53)]);
    assert_eq!(on_record(&store), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_attempt_without_an_answer_waits_for_a_day() {
    let (attempts, store, folder) = attempts("attempt-day");
    for (looked_at, waits) in [(NOW + DAY - 1, 1), (NOW + DAY, 0), (NOW - DAY + 1, 1), (NOW - DAY, 0)] {
        let attempt = attempts.begin(NOW).unwrap();
        assert_eq!(attempts.next(looked_at).unwrap(), None);
        assert_eq!(on_record(&store), waits, "{looked_at}");
        attempts.forget(&attempt).unwrap();
    }
    // One that is there is told however late, and what isn't an attempt is no matter.
    store.set_setting("updates.attempt...\\..\\x", &1).unwrap();
    let attempt = attempts.begin(NOW).unwrap();
    std::fs::write(folder.join(result_of(&attempt)), "1603").unwrap();
    let late = attempts.next(NOW + 30 * DAY).unwrap().unwrap();
    assert_eq!(late.said, Some(InstallerSaid::Failed(1603)));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_copy_that_finishes_an_update_is_told_which_one() {
    use std::ffi::OsString;
    let words = |all: &[&str]| all.iter().map(OsString::from).collect::<Vec<_>>();
    let update = || Finish {
        attempt: "0123456789abcdef".into(),
        file: "updates/x.msi".into(),
        then: "shellglow.exe".into(),
        started_with: words(&["--profile", "elsewhere"]),
    };
    let mut args = update().into_args().into_iter();
    assert_eq!(args.next(), Some(Finish::OPTION.into()));
    assert_eq!(Finish::from_args(args), Some(update()));
    // As a copy up to 0.3.1 starts it: without a name, so with one of its own.
    let old =
        Finish::from_args(words(&["updates/x.msi", "shellglow.exe", "--dpi", "2"]).into_iter()).unwrap();
    assert!(is_attempt(&old.attempt));
    assert_eq!((old.file, old.then), ("updates/x.msi".into(), "shellglow.exe".into()));
    assert_eq!(old.started_with, words(&["--dpi", "2"]));
    let too_short: [&[&str]; 4] = [&[], &["x.msi"], &["0123456789abcdef"], &["0123456789abcdef", "x.msi"]];
    for short in too_short {
        assert_eq!(Finish::from_args(words(short).into_iter()), None, "{short:?}");
    }
}

#[test]
fn an_attempt_is_only_named_as_this_program_names_it() {
    assert!(is_attempt(&crate::model::new_id()));
    for wrong in [
        "",
        "0123456789abcde",
        "0123456789abcdef0",
        "0123456789ABCDEF",
        "..\\..\\..\\..\\x.txt",
        "/etc/../../etc/x",
    ] {
        assert!(!is_attempt(wrong), "{wrong}");
    }
}

#[test]
fn finishing_runs_only_a_windows_installer() {
    let finish = |file: &str, then: &Path| {
        let (attempt, started_with) = (crate::model::new_id(), Vec::new());
        finish_update(&Finish { attempt, file: file.into(), then: then.into(), started_with })
    };
    assert!(finish("/tmp/x.deb", Path::new("/usr/bin/true")).is_err());
    // An installer for a copy it didn't put in place (portable, or one of the system's packages) is never run.
    let elsewhere = std::env::temp_dir().join("shellglow-not-installed").join("shellglow.exe");
    assert!(matches!(finish("x.msi", &elsewhere), Err(Error::Denied(_))));
}

#[test]
fn the_list_is_read_in_both_of_its_forms() {
    let hash = "a".repeat(64);
    assert_eq!(expected(format!("{hash} *f.msi\r\n").as_bytes(), "f.msi").unwrap(), hash);
    assert_eq!(
        expected(format!("\u{feff}{}  f.msi\n", hash.to_uppercase()).as_bytes(), "f.msi").unwrap(),
        hash
    );
    assert!(expected(format!("{hash}  g.msi\n").as_bytes(), "f.msi").is_err());
    assert!(expected(b"abc  f.msi\n", "f.msi").is_err());
    assert!(safe_name("shellglow_0.2.0-1~a+b_amd64.deb"));
    for bad in ["../x", ".hidden", "a b", "a/b", "a\\b", ""] {
        assert!(!safe_name(bad), "{bad}");
    }
}
