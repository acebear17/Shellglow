// SPDX-License-Identifier: GPL-3.0-only
//! Make, read and re-encrypt SSH keys, and install public keys on servers.

use super::blocking;
use crate::secret::Secret;
use crate::snippets::shell_quote;
use crate::{Error, Result};
use russh::keys::key::safe_rng;
use russh::keys::ssh_key::{LineEnding, private::RsaKeypair};
use russh::keys::{Algorithm, EcdsaCurve, HashAlg, PrivateKey, PublicKey, decode_secret_key};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyKind {
    #[default]
    Ed25519,
    EcdsaP256,
    EcdsaP384,
    EcdsaP521,
    /// 2048 to 4096 bits.
    Rsa(u16),
}

/// A key pair, ready to be stored. The private half is an OpenSSH private key.
#[derive(Clone, Debug)]
pub struct KeyPair {
    pub private: Secret,
    pub public: PublicInfo,
}

/// What may be shown about a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicInfo {
    /// `ssh-ed25519`, `ecdsa-sha2-nistp256`, `ssh-rsa`...
    pub algorithm: String,
    /// The line for `authorized_keys`.
    pub line: String,
    pub comment: String,
    /// `SHA256:...`
    pub fingerprint: String,
    pub randomart: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    OpenSsh,
    Pkcs8,
    Pkcs1,
    Sec1,
    Ppk,
}

/// What can be told about a key file without its passphrase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFile {
    pub format: Format,
    pub encrypted: bool,
}

fn problem(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("{what}: {e}"))
}

/// Make a new key pair. An empty passphrase means none. Large RSA keys take a while.
pub async fn generate(kind: KeyKind, comment: String, passphrase: Option<Secret>) -> Result<KeyPair> {
    check_comment(&comment)?;
    blocking(move || {
        let mut key = random(kind)?;
        key.set_comment(comment.as_str());
        encode(key, passphrase.as_ref())
    })
    .await
}

fn random(kind: KeyKind) -> Result<PrivateKey> {
    let ecdsa = |curve| Algorithm::Ecdsa { curve };
    let algorithm = match kind {
        KeyKind::Ed25519 => Algorithm::Ed25519,
        KeyKind::EcdsaP256 => ecdsa(EcdsaCurve::NistP256),
        KeyKind::EcdsaP384 => ecdsa(EcdsaCurve::NistP384),
        KeyKind::EcdsaP521 => ecdsa(EcdsaCurve::NistP521),
        KeyKind::Rsa(bits) => {
            if !matches!(bits, 2048 | 3072 | 4096) {
                return Err(Error::Invalid("RSA keys have 2048, 3072 or 4096 bits".into()));
            }
            let pair = RsaKeypair::random(&mut safe_rng(), bits.into());
            return Ok(pair.map_err(|e| problem("could not make the key", e))?.into());
        }
    };
    PrivateKey::random(&mut safe_rng(), algorithm).map_err(|e| problem("could not make the key", e))
}

fn check_comment(comment: &str) -> Result<()> {
    if comment.chars().any(char::is_control) {
        return Err(Error::Invalid("a key's comment is one line of text".into()));
    }
    Ok(())
}

fn encode(key: PrivateKey, passphrase: Option<&Secret>) -> Result<KeyPair> {
    let public = info(key.public_key())?;
    let key = match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => {
            key.encrypt(&mut safe_rng(), p.expose()).map_err(|e| problem("could not encrypt the key", e))?
        }
        None => key,
    };
    let text = key.to_openssh(LineEnding::LF).map_err(|e| problem("could not write the key", e))?;
    Ok(KeyPair { private: Secret::new(text.as_str()), public })
}

fn info(key: &PublicKey) -> Result<PublicInfo> {
    let fingerprint = key.fingerprint(HashAlg::Sha256);
    let algorithm = key.algorithm();
    let label = match &algorithm {
        Algorithm::Ed25519 => "[ED25519]",
        Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 } => "[ECDSA 256]",
        Algorithm::Ecdsa { curve: EcdsaCurve::NistP384 } => "[ECDSA 384]",
        Algorithm::Ecdsa { curve: EcdsaCurve::NistP521 } => "[ECDSA 521]",
        Algorithm::Rsa { .. } => "[RSA]",
        _ => "[KEY]",
    };
    Ok(PublicInfo {
        algorithm: algorithm.to_string(),
        line: key.to_openssh().map_err(|e| problem("could not write the public key", e))?,
        comment: key.comment().to_string(),
        fingerprint: fingerprint.to_string(),
        randomart: fingerprint.to_randomart(label),
    })
}

/// Read a public key: one line, as in `id_ed25519.pub`.
pub fn read_public(line: &str) -> Result<PublicInfo> {
    info(&parse_public(line)?)
}

fn parse_public(line: &str) -> Result<PublicKey> {
    let line = line.trim();
    let key = PublicKey::from_openssh(line).map_err(|e| problem("that is not a public key", e))?;
    if line.chars().any(|c| c.is_control() && c != '\t') {
        return Err(Error::Invalid("a public key is one line of text".into()));
    }
    Ok(key)
}

/// Say what kind of private key a text is.
pub fn inspect(text: &Secret) -> Result<KeyFile> {
    let text = text.expose().trim_start();
    let file = |format, encrypted| Ok(KeyFile { format, encrypted });
    let first = text.lines().next().unwrap_or_default().trim_end();
    if first.starts_with("PuTTY-User-Key-File-") {
        let cipher = text.lines().find_map(|l| l.strip_prefix("Encryption:")).map(str::trim);
        return file(Format::Ppk, cipher != Some("none"));
    }
    match first {
        "-----BEGIN OPENSSH PRIVATE KEY-----" => {
            let key = PrivateKey::from_openssh(text).map_err(|e| problem("the key is damaged", e))?;
            file(Format::OpenSsh, key.is_encrypted())
        }
        "-----BEGIN PRIVATE KEY-----" => file(Format::Pkcs8, false),
        "-----BEGIN ENCRYPTED PRIVATE KEY-----" => file(Format::Pkcs8, true),
        "-----BEGIN RSA PRIVATE KEY-----" => file(Format::Pkcs1, text.contains("DEK-Info:")),
        "-----BEGIN EC PRIVATE KEY-----" => file(Format::Sec1, text.contains("DEK-Info:")),
        _ => Err(Error::Invalid("that is not a private key".into())),
    }
}

/// Read a private key of any supported format. The result is in OpenSSH format, encrypted with the same
/// passphrase if the original was.
pub async fn load(text: Secret, passphrase: Option<Secret>) -> Result<KeyPair> {
    blocking(move || {
        let (key, encrypted) = decode(&text, passphrase.as_ref())?;
        encode(key, passphrase.as_ref().filter(|_| encrypted))
    })
    .await
}

fn decode(text: &Secret, passphrase: Option<&Secret>) -> Result<(PrivateKey, bool)> {
    let encrypted = inspect(text)?.encrypted;
    let passphrase = passphrase.filter(|p| encrypted && !p.is_empty());
    if encrypted && passphrase.is_none() {
        return Err(Error::Auth("this key needs its passphrase".into()));
    }
    let key = decode_secret_key(text.expose().trim_start(), passphrase.map(Secret::expose));
    match key {
        Ok(key) => Ok((key, encrypted)),
        Err(_) if encrypted => Err(Error::Auth("the passphrase is wrong, or the key is damaged".into())),
        Err(e) => Err(problem("the key cannot be read", e)),
    }
}

/// A command that adds a public key to the signed-in person's `authorized_keys`, once.
///
/// It works in any login shell, keeps new files private, keeps existing lines, and says nothing when the key
/// is already there.
pub fn install_command(public_line: &str) -> Result<String> {
    let key = parse_public(public_line)?;
    let line = key.to_openssh().map_err(|e| problem("could not write the public key", e))?;
    let body = line.split(' ').nth(1).unwrap_or_default().to_string();
    let script = format!(
        "umask 077; d=\"$HOME/.ssh\"; f=\"$d/authorized_keys\"; \
         mkdir -p \"$d\" && touch \"$f\" || exit 1; \
         if grep -v \"^[[:space:]]*#\" \"$f\" | grep -qF -- {body}; then exit 0; fi; \
         if [ -s \"$f\" ] && [ -n \"$(tail -c 1 \"$f\")\" ]; then echo >> \"$f\" || exit 1; fi; \
         printf \"%s\\n\" {line} >> \"$f\" || exit 1; \
         if command -v restorecon > /dev/null 2>&1; then restorecon -F \"$d\" \"$f\" > /dev/null 2>&1; fi; \
         exit 0",
        body = shell_quote(&body),
        line = shell_quote(&line),
    );
    Ok(format!("exec sh -c {}", shell_quote(&script)))
}

#[cfg(test)]
mod tests {
    use super::super::testing::Folder;
    use super::*;

    fn secret(text: &str) -> Option<Secret> {
        Some(Secret::new(text))
    }

    #[tokio::test]
    async fn every_kind_of_key_is_made_and_read_back() {
        for (kind, name) in [
            (KeyKind::Ed25519, "ssh-ed25519"),
            (KeyKind::EcdsaP256, "ecdsa-sha2-nistp256"),
            (KeyKind::EcdsaP384, "ecdsa-sha2-nistp384"),
            (KeyKind::EcdsaP521, "ecdsa-sha2-nistp521"),
            (KeyKind::Rsa(2048), "ssh-rsa"),
        ] {
            let made = generate(kind, "ana@pc".into(), None).await.unwrap();
            assert_eq!(made.public.algorithm, name);
            assert!(made.public.line.starts_with(&format!("{name} AAAA")), "{}", made.public.line);
            assert!(made.public.line.ends_with(" ana@pc"));
            assert!(made.public.fingerprint.starts_with("SHA256:"));
            assert_eq!(made.public.randomart.lines().count(), 11);
            let file = inspect(&made.private).unwrap();
            assert_eq!(file, KeyFile { format: Format::OpenSsh, encrypted: false });
            assert_eq!(load(made.private, None).await.unwrap().public, made.public);
            assert_eq!(read_public(&made.public.line).unwrap(), made.public);
        }
    }

    #[tokio::test]
    async fn passphrases_protect() {
        let made = generate(KeyKind::Ed25519, "c".into(), secret("one")).await.unwrap();
        assert!(inspect(&made.private).unwrap().encrypted);
        assert!(matches!(load(made.private.clone(), None).await, Err(Error::Auth(_))));
        assert!(matches!(load(made.private.clone(), secret("two")).await, Err(Error::Auth(_))));
        let loaded = load(made.private.clone(), secret("one")).await.unwrap();
        assert_eq!(loaded.public, made.public);
        assert!(inspect(&loaded.private).unwrap().encrypted, "loading never takes protection away");
    }

    #[tokio::test]
    async fn only_the_rsa_sizes_offered_are_made() {
        for bits in [1024, 2304, 3840, 8192] {
            assert!(
                matches!(generate(KeyKind::Rsa(bits), "c".into(), None).await, Err(Error::Invalid(_))),
                "{bits}"
            );
        }
    }

    #[tokio::test]
    async fn other_formats_are_read() {
        let pkcs8 = "-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEINTuctv5E1hK1bbY8fdp+K06/nwoy/HU++CXqI9EdVhC\n-----END PRIVATE KEY-----\n";
        let key = load(Secret::new(format!("\n{pkcs8}").replace('\n', "\r\n")), None).await.unwrap();
        assert_eq!(inspect(&Secret::new(pkcs8)).unwrap().format, Format::Pkcs8);
        assert!(key.public.line.starts_with("ssh-ed25519 "));
        let mut encrypted = Vec::new();
        let plain = decode(&Secret::new(pkcs8), None).unwrap().0;
        russh::keys::encode_pkcs8_pem_encrypted(&plain, b"pw", 100, &mut encrypted).unwrap();
        let encrypted = Secret::new(String::from_utf8(encrypted).unwrap());
        assert!(inspect(&encrypted).unwrap().encrypted);
        assert!(matches!(load(encrypted.clone(), secret("no")).await, Err(Error::Auth(_))));
        assert_eq!(load(encrypted, secret("pw")).await.unwrap().public.fingerprint, key.public.fingerprint);
    }

    /// A throwaway example key published with the ssh-key crate; its passphrase is "123".
    const PPK: &str = "PuTTY-User-Key-File-3: ssh-ed25519
Encryption: aes256-cbc
Comment: user@example.com
Public-Lines: 2
AAAAC3NzaC1lZDI1NTE5AAAAILM+rvN+ot98qgEN796jTiQfZfG1KaT0PtFDJ/XF
Sqti
Key-Derivation: Argon2id
Argon2-Memory: 8192
Argon2-Passes: 34
Argon2-Parallelism: 1
Argon2-Salt: 63d1d43f7bf7700720496646a2f5ec17
Private-Lines: 1
DyWtExZ3dxFutnb12tIwXBC6kWdozrvP+r6faHKBGDb4+qEar9XBiC0BmGySMHUi
Private-MAC: 52fd00d4ef47ebc506e4e709486c0c6bc0606e24fe2c6cb1b3d168f4da238a66
";

    #[tokio::test]
    async fn ppk_files_are_read() {
        let ppk = Secret::new(PPK);
        assert_eq!(inspect(&ppk).unwrap(), KeyFile { format: Format::Ppk, encrypted: true });
        assert!(matches!(load(ppk.clone(), None).await, Err(Error::Auth(_))));
        assert!(matches!(load(ppk.clone(), secret("no")).await, Err(Error::Auth(_))));
        let loaded = load(ppk, secret("123")).await.unwrap();
        assert_eq!(
            loaded.public.line,
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILM+rvN+ot98qgEN796jTiQfZfG1KaT0PtFDJ/XFSqti user@example.com"
        );
        let file = inspect(&loaded.private).unwrap();
        assert_eq!(file, KeyFile { format: Format::OpenSsh, encrypted: true });
    }

    #[tokio::test]
    async fn nonsense_is_refused() {
        for text in
            ["", "hello", "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----"]
        {
            assert!(matches!(load(Secret::new(text), None).await, Err(Error::Invalid(_))), "{text}");
        }
        assert!(read_public("ssh-ed25519 nope").is_err());
        assert!(generate(KeyKind::Rsa(1024), String::new(), None).await.is_err());
        assert!(generate(KeyKind::Ed25519, "a\nb".into(), None).await.is_err());
    }

    #[tokio::test]
    async fn install_command_is_safe_to_paste() {
        let key = generate(KeyKind::Ed25519, "it's $(me) `x`".into(), None).await.unwrap();
        let command = install_command(&key.public.line).unwrap();
        assert!(command.starts_with("exec sh -c '") && command.contains("umask 077"));
        assert!(!command.contains('\n'));
        assert!(install_command("ssh-ed25519 x; reboot").is_err());
        assert!(install_command(&format!("{}\nssh-rsa AAAA", key.public.line)).is_err());
    }

    /// Runs the command for real where there is a POSIX shell; elsewhere the text checks above have to do.
    #[tokio::test]
    async fn installing_twice_adds_one_line() {
        use std::process::Command;
        let Ok(probe) = Command::new("sh").args(["-c", "exit 0"]).output() else { return };
        if !probe.status.success() {
            return;
        }
        let folder = Folder::new();
        let file = folder.write(".ssh/authorized_keys", "# mine\nssh-rsa AAAAold old"); // no line break at the end
        let key = generate(KeyKind::Ed25519, "it's $(me) `x`".into(), None).await.unwrap();
        let other = generate(KeyKind::EcdsaP256, "two".into(), None).await.unwrap();
        for line in [&key.public.line, &key.public.line, &other.public.line] {
            folder.write("run.sh", install_command(line).unwrap());
            let home = folder.path().to_string_lossy().replace('\\', "/");
            let out = Command::new("sh")
                .arg("run.sh")
                .current_dir(folder.path())
                .env("HOME", home)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        }
        let text = std::fs::read_to_string(file).unwrap();
        let want = format!("# mine\nssh-rsa AAAAold old\n{}\n{}\n", key.public.line, other.public.line);
        assert_eq!(text, want);
    }
}
