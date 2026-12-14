//! Node identity: an Ed25519 signing key plus an X25519 key-agreement key.
//!
//! A node's overlay address is derived from its two public keys, so an
//! address cannot be claimed without holding the matching secret keys.
//! No IP address, DNS name or registry is involved.

use std::fmt;
use std::path::Path;
use std::str::FromStr;

use anyhow::{bail, Context, Result};
use data_encoding::BASE32_NOPAD;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey as XPublic, StaticSecret};

/// Length of an overlay address in bytes (128 bits).
pub const ADDR_LEN: usize = 16;

const ADDR_DOMAIN: &[u8] = b"qxp-addr-v0";

/// A 128-bit overlay address: `SHA-256("qxp-addr-v0" || ed25519_pub || x25519_pub)[..16]`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address(pub [u8; ADDR_LEN]);

impl Address {
    pub fn as_bytes(&self) -> &[u8; ADDR_LEN] {
        &self.0
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&BASE32_NOPAD.encode(&self.0).to_ascii_lowercase())
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({self})")
    }
}

impl FromStr for Address {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        let up = s.trim().to_ascii_uppercase();
        let bytes = BASE32_NOPAD
            .decode(up.as_bytes())
            .with_context(|| format!("not a QXP address: {s:?}"))?;
        if bytes.len() != ADDR_LEN {
            bail!("not a QXP address: {s:?} (wrong length)");
        }
        let mut a = [0u8; ADDR_LEN];
        a.copy_from_slice(&bytes);
        Ok(Address(a))
    }
}

impl serde::Serialize for Address {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for Address {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// The public half of an identity, as carried in announces and messages.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PublicId {
    pub ed: [u8; 32],
    pub x: [u8; 32],
}

impl PublicId {
    pub fn address(&self) -> Address {
        let mut h = Sha256::new();
        h.update(ADDR_DOMAIN);
        h.update(self.ed);
        h.update(self.x);
        let d = h.finalize();
        let mut a = [0u8; ADDR_LEN];
        a.copy_from_slice(&d[..ADDR_LEN]);
        Address(a)
    }

    /// Verify an Ed25519 signature by this identity (strict verification).
    pub fn verify(&self, msg: &[u8], sig: &[u8; 64]) -> bool {
        let Ok(vk) = VerifyingKey::from_bytes(&self.ed) else {
            return false;
        };
        vk.verify_strict(msg, &Signature::from_bytes(sig)).is_ok()
    }
}

/// A full identity with secret keys.
pub struct Identity {
    ed: SigningKey,
    x: StaticSecret,
}

impl Identity {
    pub fn generate() -> Self {
        let (ed, x) = (random_secret(), random_secret());
        Identity {
            ed: SigningKey::from_bytes(&ed),
            x: StaticSecret::from(*x),
        }
    }

    pub fn public(&self) -> PublicId {
        PublicId {
            ed: self.ed.verifying_key().to_bytes(),
            x: XPublic::from(&self.x).to_bytes(),
        }
    }

    pub fn address(&self) -> Address {
        self.public().address()
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        self.ed.sign(msg).to_bytes()
    }

    pub fn x_secret(&self) -> &StaticSecret {
        &self.x
    }

    fn to_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.ed.to_bytes());
        out[32..].copy_from_slice(&self.x.to_bytes());
        out
    }

    fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() != 64 {
            bail!("identity file has wrong length {}", b.len());
        }
        let mut ed = zeroize::Zeroizing::new([0u8; 32]);
        ed.copy_from_slice(&b[..32]);
        let mut x = zeroize::Zeroizing::new([0u8; 32]);
        x.copy_from_slice(&b[32..]);
        Ok(Identity {
            ed: SigningKey::from_bytes(&ed),
            x: StaticSecret::from(*x),
        })
    }

    /// Load the identity at `path`, or create one (mode 0600) if absent.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(path)?.permissions().mode();
                if mode & 0o077 != 0 {
                    bail!(
                        "{} is readable by other users (mode {:o}); run `chmod 600 {}`",
                        path.display(),
                        mode & 0o777,
                        path.display()
                    );
                }
            }
            let b = zeroize::Zeroizing::new(
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
            );
            return Self::from_bytes(&b);
        }
        let id = Self::generate();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write_private(path, zeroize::Zeroizing::new(id.to_bytes()).as_ref())?;
        Ok(id)
    }
}

/// 32 bytes from the operating system's CSPRNG, wiped when dropped.
pub(crate) fn random_secret() -> zeroize::Zeroizing<[u8; 32]> {
    let mut b = zeroize::Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(b.as_mut());
    b
}

/// Write a file readable only by the owner (on Unix).
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    f.write_all(data)?;
    // On disk before any rename makes it the live file.
    f.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_roundtrip_and_binding() {
        let id = Identity::generate();
        let a = id.address();
        let s = a.to_string();
        assert_eq!(s.len(), 26);
        assert_eq!(s.parse::<Address>().unwrap(), a);
        // Changing either key changes the address.
        let mut p = id.public();
        p.x[0] ^= 1;
        assert_ne!(p.address(), a);
    }

    #[test]
    fn sign_verify() {
        let id = Identity::generate();
        let sig = id.sign(b"hello");
        assert!(id.public().verify(b"hello", &sig));
        assert!(!id.public().verify(b"hellp", &sig));
    }

    #[test]
    fn persist() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("identity.key");
        let a = Identity::load_or_create(&p).unwrap().address();
        let b = Identity::load_or_create(&p).unwrap().address();
        assert_eq!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
            let e = Identity::load_or_create(&p)
                .err()
                .expect("world-readable key must be refused");
            assert!(e.to_string().contains("chmod 600"));
        }
    }

    #[test]
    fn bad_address_rejected() {
        assert!("not-an-address".parse::<Address>().is_err());
        assert!("aaaa".parse::<Address>().is_err());
    }
}
