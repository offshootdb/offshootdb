//! NOT ENCRYPTION: a sealer for tests that XORs with a counter stream anyone can rebuild and adds
//! a 16-byte tag anyone can compute. M08 has the real one.
//!
//! The stream and the tag depend on the nonce alone, so the sealed golden block can be opened by
//! every later version of the tests. Changing either of them makes that file unreadable.

use base::{DomainId, Error, KeyId, Result};
use format::block::{Opener, Sealer, TAG_BYTES};
use std::sync::atomic::{AtomicU64, Ordering};

/// The domain and the key that every sealed test block names.
pub const DOMAIN: DomainId = DomainId(7);
pub const KEY: KeyId = KeyId(3);

/// Sealer and Opener in one. Its nonces count up from 1.
#[derive(Debug, Default)]
pub struct TestSealer {
    nonces: AtomicU64,
}

/// One step of the SplitMix64 generator (Steele, Lea and Flood, 2014).
fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn seed(nonce: &[u8; 12]) -> u64 {
    nonce
        .iter()
        .fold(0, |seed, &byte| mix(seed ^ u64::from(byte)))
}

/// XORs `bytes` with the words `mix(seed + counter)`, the counter from 0.
fn crypt(nonce: &[u8; 12], bytes: &mut [u8]) {
    let seed = seed(nonce);
    for (counter, chunk) in (0u64..).zip(bytes.chunks_mut(8)) {
        let word = mix(seed.wrapping_add(counter)).to_le_bytes();
        for (byte, key) in chunk.iter_mut().zip(word) {
            *byte ^= key;
        }
    }
}

/// Two sums over the nonce, the lengths, the additional data and the body.
fn tag(nonce: &[u8; 12], aad: &[u8], body: &[u8]) -> [u8; TAG_BYTES] {
    let mut low = seed(nonce);
    let mut high = mix(low);
    let lengths = [aad.len() as u64, body.len() as u64];
    let lengths = lengths.iter().flat_map(|length| length.to_le_bytes());
    for byte in lengths
        .chain(aad.iter().copied())
        .chain(body.iter().copied())
    {
        low = (low ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
        high = (high.rotate_left(5) ^ u64::from(byte)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    let mut tag = [0; TAG_BYTES];
    let words = [low.to_le_bytes(), high.to_le_bytes()];
    for (byte, sum) in tag.iter_mut().zip(words.iter().flatten()) {
        *byte = *sum;
    }
    tag
}

impl Sealer for TestSealer {
    fn domain(&self) -> DomainId {
        DOMAIN
    }

    fn key_id(&self) -> KeyId {
        KEY
    }

    fn next_nonce(&self) -> Result<[u8; 12]> {
        let count = self.nonces.fetch_add(1, Ordering::Relaxed) + 1;
        let mut nonce = [0; 12];
        for (byte, part) in nonce.iter_mut().zip(count.to_le_bytes()) {
            *byte = part;
        }
        Ok(nonce)
    }

    fn seal(&self, nonce: &[u8; 12], aad: &[u8], body: &mut Vec<u8>) -> Result<()> {
        crypt(nonce, body);
        let tag = tag(nonce, aad, body);
        body.extend_from_slice(&tag);
        Ok(())
    }
}

impl Opener for TestSealer {
    fn open(
        &self,
        domain: DomainId,
        key_id: KeyId,
        nonce: &[u8; 12],
        aad: &[u8],
        body: &mut Vec<u8>,
    ) -> Result<()> {
        let wrong = || Error::Corrupt {
            what: "a tag that does not match",
            file: String::new(),
            offset: 0,
        };
        if (domain, key_id) != (DOMAIN, KEY) {
            return Err(Error::NotFound { what: "key" });
        }
        let len = body.len().checked_sub(TAG_BYTES).ok_or_else(wrong)?;
        let (sealed, stored) = body.split_at_checked(len).ok_or_else(wrong)?;
        if stored != tag(nonce, aad, sealed) {
            return Err(wrong());
        }
        body.truncate(len);
        crypt(nonce, body);
        Ok(())
    }
}
