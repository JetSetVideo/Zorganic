//! Secret_ID: a 256-bit instance identity minted on first install.
//!
//! `digest = SHA-256("maxnager.secret.v1" ‖ nonce₂₅₆ ‖ host_uuid ‖ model ‖ cpu ‖ version)`
//!
//! * The 32-byte nonce comes from the kernel CSPRNG → unguessable.
//! * Host UUID / model / CPU anchor it to this machine; the app version it
//!   was minted under is mixed in and recorded.
//! * The displayed Secret_ID is the first 16 digest bytes shaped as an
//!   RFC 4122 v4 UUID; the full digest is stored alongside.
//! * The `maxnager.*.v1` domain tags predate the rename to Zorganic and are
//!   frozen on purpose: changing them would change the hardware fingerprint
//!   and silently re-mint every existing instance's Secret_ID.
//! * A separate, non-secret hardware fingerprint is stored so a config file
//!   copied to another machine is detected and re-minted.

use crate::crypto::{Sha256, hex, random_bytes};
use crate::sysinfo::SystemSpecs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareAnchor {
    pub host_uuid: [u8; 16],
    pub model: String,
    pub cpu_brand: String,
}

impl HardwareAnchor {
    pub fn from_specs(s: &SystemSpecs) -> HardwareAnchor {
        HardwareAnchor { host_uuid: s.host_uuid, model: s.model.clone(), cpu_brand: s.cpu_brand.clone() }
    }

    /// 64-bit public fingerprint of the hardware traits (hex). Not secret.
    pub fn fingerprint(&self) -> String {
        let mut h = Sha256::new();
        h.field(b"maxnager.hw.v1");
        self.absorb(&mut h);
        hex(&h.finalize()[..8])
    }

    fn absorb(&self, h: &mut Sha256) {
        h.field(&self.host_uuid);
        h.field(self.model.as_bytes());
        h.field(self.cpu_brand.as_bytes());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretId {
    pub uuid: String,
    pub digest_hex: String,
}

pub fn mint(anchor: &HardwareAnchor, version: &str) -> std::io::Result<SecretId> {
    let nonce: [u8; 32] = random_bytes()?;
    Ok(mint_with_nonce(anchor, version, &nonce))
}

pub fn mint_with_nonce(anchor: &HardwareAnchor, version: &str, nonce: &[u8; 32]) -> SecretId {
    let mut h = Sha256::new();
    h.field(b"maxnager.secret.v1");
    h.field(nonce);
    anchor.absorb(&mut h);
    h.field(version.as_bytes());
    let digest = h.finalize();
    SecretId { uuid: uuid_v4_shape(&digest), digest_hex: hex(&digest) }
}

fn uuid_v4_shape(d: &[u8; 32]) -> String {
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
    let x = hex(&b);
    format!("{}-{}-{}-{}-{}", &x[0..8], &x[8..12], &x[12..16], &x[16..20], &x[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> HardwareAnchor {
        HardwareAnchor { host_uuid: [7; 16], model: "Mac14,6".into(), cpu_brand: "Apple M2 Max".into() }
    }

    #[test]
    fn deterministic_for_same_inputs_and_well_formed() {
        let a = mint_with_nonce(&anchor(), "0.1.0-alpha", &[1; 32]);
        let b = mint_with_nonce(&anchor(), "0.1.0-alpha", &[1; 32]);
        assert_eq!(a, b);
        assert_eq!(a.uuid.len(), 36);
        assert_eq!(&a.uuid[14..15], "4", "version nibble");
        assert!(matches!(&a.uuid[19..20], "8" | "9" | "a" | "b"), "variant bits");
        assert_eq!(a.digest_hex.len(), 64);
    }

    #[test]
    fn every_input_changes_the_secret() {
        let base = mint_with_nonce(&anchor(), "0.1.0-alpha", &[1; 32]);
        assert_ne!(base, mint_with_nonce(&anchor(), "0.1.0-alpha", &[2; 32]));
        assert_ne!(base, mint_with_nonce(&anchor(), "0.2.0", &[1; 32]));
        let mut other = anchor();
        other.host_uuid[0] ^= 1;
        assert_ne!(base, mint_with_nonce(&other, "0.1.0-alpha", &[1; 32]));
        assert_ne!(anchor().fingerprint(), other.fingerprint());
    }

    #[test]
    fn live_mint_is_random() {
        let a = mint(&anchor(), "v").unwrap();
        let b = mint(&anchor(), "v").unwrap();
        assert_ne!(a.uuid, b.uuid);
        assert_eq!(anchor().fingerprint().len(), 16);
    }
}
