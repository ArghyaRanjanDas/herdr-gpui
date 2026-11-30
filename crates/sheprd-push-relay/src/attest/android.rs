//! Android Key Attestation: the proof that a P-256 key was generated in
//! Android Keystore (TEE or StrongBox) by a genuine copy of the Android app,
//! bound to the relay's challenge.
//!
//! Verification mirrors Apple App Attest in [`super`]:
//! 1. The X.509 certificate chain (2..=6 DER certificates) chains to a
//!    configured trusted root (Google Hardware Attestation Root CA in
//!    production), each CA allowed to sign at its depth, all valid at `now_s`,
//!    and the leaf is not a CA.
//! 2. The leaf's uncompressed P-256 public key hashes to `key_id`.
//! 3. The leaf's Android Key Attestation extension (`1.3.6.1.4.1.11129.2.1.17`)
//!    carries `attestationChallenge == client_data_hash`, meets the configured
//!    hardware security level (TEE or StrongBox unless software attestation is
//!    explicitly enabled for sandbox/dev), and its `attestationApplicationId`
//!    (`AuthorizationList` tag `[709]`) names this Android package and one of
//!    its configured APK signing certificate SHA-256 digests.

use super::{Error, KeyId, certificate, is_ca, issued_by};
use sha2::{Digest as _, Sha256};
use x509_parser::{oid_registry::Oid, time::ASN1Time};

/// Android Key Attestation X.509 extension OID (`1.3.6.1.4.1.11129.2.1.17`).
const ATTESTATION_OID: &[u64] = &[1, 3, 6, 1, 4, 1, 11_129, 2, 1, 17];
/// `AuthorizationList` context-specific tag for `attestationApplicationId`.
const TAG_ATTESTATION_APPLICATION_ID: u32 = 709;
/// Minimum and maximum certificates accepted in an Android attestation chain.
pub const MIN_CHAIN: usize = 2;
pub const MAX_CHAIN: usize = 6;

/// Android Keymaster/KeyMint attestation security level.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecurityLevel {
    Software,
    TrustedEnvironment,
    StrongBox,
}

impl SecurityLevel {
    fn from_der(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Software),
            1 => Some(Self::TrustedEnvironment),
            2 => Some(Self::StrongBox),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_hardware(self) -> bool {
        matches!(self, Self::TrustedEnvironment | Self::StrongBox)
    }
}

/// What a valid Android key attestation proves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidAttested {
    pub public_key: [u8; 65],
    pub security_level: SecurityLevel,
}

/// Verifies Android Key Attestation chains for one Android package and its
/// signing certificate digests against trusted attestation roots.
#[derive(Clone, Debug)]
pub struct AndroidVerifier {
    allow_software: bool,
    package_name: String,
    roots: Vec<Vec<u8>>,
    signature_digests: Vec<[u8; 32]>,
}

impl AndroidVerifier {
    #[must_use]
    pub fn new(
        package_name: String,
        signature_digests: Vec<[u8; 32]>,
        roots: Vec<Vec<u8>>,
        allow_software: bool,
    ) -> Self {
        Self {
            allow_software,
            package_name,
            roots,
            signature_digests,
        }
    }

    /// Checks `chain` (leaf first, root or intermediate last) for `key_id`,
    /// made over `client_data_hash` (the SHA-256 of the relay's challenge),
    /// at `now_s`.
    pub fn verify(
        &self,
        chain: &[Vec<u8>],
        key_id: &KeyId,
        client_data_hash: &[u8; 32],
        now_s: u64,
    ) -> Result<AndroidAttested, Error> {
        if !(MIN_CHAIN..=MAX_CHAIN).contains(&chain.len()) || self.roots.is_empty() {
            return Err(Error::Format);
        }
        let now = i64::try_from(now_s)
            .ok()
            .and_then(|now| ASN1Time::from_timestamp(now).ok())
            .ok_or(Error::Chain)?;

        let certs: Vec<_> = chain
            .iter()
            .map(|der| certificate(der))
            .collect::<Result<_, _>>()?;
        let leaf = certs.first().ok_or(Error::Format)?;
        if is_ca(leaf) {
            return Err(Error::Chain);
        }
        // Verify each link child -> parent with accurate intermediate CA depth.
        for (idx, pair) in certs.windows(2).enumerate() {
            let below = u32::try_from(idx).map_err(|_| Error::Chain)?;
            if !issued_by(&pair[0], &pair[1], below, now) {
                return Err(Error::Chain);
            }
        }
        let top = certs.last().ok_or(Error::Format)?;
        let top_der = chain.last().ok_or(Error::Format)?;
        let intermediates_below_top =
            u32::try_from(certs.len().saturating_sub(2)).map_err(|_| Error::Chain)?;
        let intermediates_including_top =
            u32::try_from(certs.len().saturating_sub(1)).map_err(|_| Error::Chain)?;
        let anchored = self.roots.iter().any(|root_der| {
            let Ok(root) = certificate(root_der) else {
                return false;
            };
            if root_der.as_slice() == top_der.as_slice() {
                issued_by(&root, &root, intermediates_below_top, now)
            } else {
                issued_by(&root, &root, intermediates_including_top, now)
                    && issued_by(top, &root, intermediates_including_top, now)
            }
        });
        if !anchored {
            return Err(Error::Chain);
        }

        let public_key: [u8; 65] = leaf
            .public_key()
            .subject_public_key
            .data
            .as_ref()
            .try_into()
            .map_err(|_| Error::Key)?;
        if Sha256::digest(public_key).as_slice() != key_id {
            return Err(Error::Key);
        }

        let oid = Oid::from(ATTESTATION_OID).map_err(|_| Error::Format)?;
        let extension = leaf
            .get_extension_unique(&oid)
            .ok()
            .flatten()
            .ok_or(Error::Format)?;
        let parsed = parse_key_description(extension.value)?;
        if !self.allow_software && !parsed.security_level.is_hardware() {
            return Err(Error::SecurityLevel);
        }
        if parsed.challenge != client_data_hash {
            return Err(Error::Nonce);
        }
        if !parsed.packages.contains(&self.package_name.as_bytes()) {
            return Err(Error::App);
        }
        if !self.signature_digests.is_empty()
            && !parsed.signature_digests.iter().any(|sig| {
                self.signature_digests
                    .iter()
                    .any(|want| *sig == want.as_slice())
            })
        {
            return Err(Error::App);
        }
        Ok(AndroidAttested {
            public_key,
            security_level: parsed.security_level,
        })
    }
}

struct ParsedKeyDescription<'a> {
    security_level: SecurityLevel,
    challenge: &'a [u8],
    packages: Vec<&'a [u8]>,
    signature_digests: Vec<&'a [u8]>,
}

fn parse_key_description(der: &[u8]) -> Result<ParsedKeyDescription<'_>, Error> {
    let (seq, rest) = expect_universal(der, 0x30)?;
    if !rest.is_empty() {
        return Err(Error::Format);
    }
    let mut cur = seq;
    // attestationVersion INTEGER
    let (_, next) = expect_universal(cur, 0x02)?;
    cur = next;
    // attestationSecurityLevel ENUMERATED
    let (level_bytes, next) = expect_universal(cur, 0x0a)?;
    if level_bytes.len() != 1 {
        return Err(Error::Format);
    }
    let security_level = SecurityLevel::from_der(level_bytes[0]).ok_or(Error::Format)?;
    cur = next;
    // keymasterVersion INTEGER
    let (_, next) = expect_universal(cur, 0x02)?;
    cur = next;
    // keymasterSecurityLevel ENUMERATED
    let (_, next) = expect_universal(cur, 0x0a)?;
    cur = next;
    // attestationChallenge OCTET STRING
    let (challenge, next) = expect_universal(cur, 0x04)?;
    cur = next;
    // uniqueId OCTET STRING
    let (_, next) = expect_universal(cur, 0x04)?;
    cur = next;
    // softwareEnforced AuthorizationList (SEQUENCE)
    let (software, next) = expect_universal(cur, 0x30)?;
    cur = next;
    // teeEnforced AuthorizationList (SEQUENCE)
    let (tee, rest) = expect_universal(cur, 0x30)?;
    if !rest.is_empty() {
        return Err(Error::Format);
    }

    let app_id = find_context_tag(software, TAG_ATTESTATION_APPLICATION_ID)
        .or_else(|| find_context_tag(tee, TAG_ATTESTATION_APPLICATION_ID))
        .ok_or(Error::App)?;
    let (app_id_octets, trailing) = expect_universal(app_id, 0x04)?;
    if !trailing.is_empty() {
        return Err(Error::Format);
    }
    let app = parse_application_id(app_id_octets)?;
    Ok(ParsedKeyDescription {
        security_level,
        challenge,
        packages: app.packages,
        signature_digests: app.signature_digests,
    })
}

struct ParsedApplicationId<'a> {
    packages: Vec<&'a [u8]>,
    signature_digests: Vec<&'a [u8]>,
}

fn parse_application_id(der: &[u8]) -> Result<ParsedApplicationId<'_>, Error> {
    let (seq, rest) = expect_universal(der, 0x30)?;
    if !rest.is_empty() {
        return Err(Error::Format);
    }
    let (pkg_set, next) = expect_universal(seq, 0x31)?;
    let (sig_set, rest) = expect_universal(next, 0x31)?;
    if !rest.is_empty() {
        return Err(Error::Format);
    }

    let mut packages = Vec::new();
    let mut cur = pkg_set;
    while !cur.is_empty() {
        let (pkg_info, next) = expect_universal(cur, 0x30)?;
        let (pkg_name, version_rest) = expect_universal(pkg_info, 0x04)?;
        let (_, trailing) = expect_universal(version_rest, 0x02)?;
        if !trailing.is_empty() {
            return Err(Error::Format);
        }
        packages.push(pkg_name);
        cur = next;
    }

    let mut digests = Vec::new();
    let mut cur = sig_set;
    while !cur.is_empty() {
        let (digest, next) = expect_universal(cur, 0x04)?;
        digests.push(digest);
        cur = next;
    }

    Ok(ParsedApplicationId {
        packages,
        signature_digests: digests,
    })
}

struct DerTlv<'a> {
    class: u8,
    constructed: bool,
    tag: u32,
    value: &'a [u8],
    rest: &'a [u8],
}

fn find_context_tag(mut list: &[u8], target_tag: u32) -> Option<&[u8]> {
    while !list.is_empty() {
        let tlv = read_tlv(list).ok()?;
        if tlv.class == 2 && tlv.constructed && tlv.tag == target_tag {
            return Some(tlv.value);
        }
        list = tlv.rest;
    }
    None
}

fn expect_universal(input: &[u8], expected_first: u8) -> Result<(&[u8], &[u8]), Error> {
    let first = *input.first().ok_or(Error::Format)?;
    if first != expected_first {
        return Err(Error::Format);
    }
    let (len, after_len) = read_length(input.get(1..).ok_or(Error::Format)?)?;
    let (value, rest) = after_len.split_at_checked(len).ok_or(Error::Format)?;
    Ok((value, rest))
}

fn read_tlv(input: &[u8]) -> Result<DerTlv<'_>, Error> {
    let first = *input.first().ok_or(Error::Format)?;
    let class = first >> 6;
    let constructed = (first & 0x20) != 0;
    let low = first & 0x1f;
    let (tag, after_tag) = if low < 31 {
        (u32::from(low), input.get(1..).ok_or(Error::Format)?)
    } else {
        let mut tag = 0u32;
        let mut idx = 1usize;
        loop {
            let byte = *input.get(idx).ok_or(Error::Format)?;
            idx += 1;
            tag = tag
                .checked_shl(7)
                .ok_or(Error::Format)?
                .checked_add(u32::from(byte & 0x7f))
                .ok_or(Error::Format)?;
            if (byte & 0x80) == 0 {
                break;
            }
            if idx > 5 {
                return Err(Error::Format);
            }
        }
        (tag, input.get(idx..).ok_or(Error::Format)?)
    };
    let (len, after_len) = read_length(after_tag)?;
    let (value, rest) = after_len.split_at_checked(len).ok_or(Error::Format)?;
    Ok(DerTlv {
        class,
        constructed,
        tag,
        value,
        rest,
    })
}

fn read_length(input: &[u8]) -> Result<(usize, &[u8]), Error> {
    let first = *input.first().ok_or(Error::Format)?;
    if (first & 0x80) == 0 {
        return Ok((usize::from(first), input.get(1..).ok_or(Error::Format)?));
    }
    let count = usize::from(first & 0x7f);
    if count == 0 || count > 4 {
        return Err(Error::Format);
    }
    let (len_bytes, rest) = input
        .get(1..)
        .ok_or(Error::Format)?
        .split_at_checked(count)
        .ok_or(Error::Format)?;
    let mut len = 0usize;
    for &byte in len_bytes {
        len = (len << 8) | usize::from(byte);
    }
    Ok((len, rest))
}
