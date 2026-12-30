//! Security service: the secure exchange that obtains the AES-128 session key
//! and the validation that proves both sides hold it.

use aes::Aes128;
use aes::cipher::block_padding::{NoPadding, Pkcs7};
use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyInit};
use alloc::boxed::Box;
use alloc::vec::Vec;
use rsa::rand_core::TryCryptoRng;
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PrivateKey};

use crate::Error;
use crate::checksum::crc16_le;

/// Modulus size of the throwaway key pair.
pub const RSA_BITS: usize = 1024;

pub(crate) const SECURE_EXCHANGE: u8 = 0x02;
pub(crate) const VALIDATION: u8 = 0x03;

/// Layout of the RSA-decrypted secure-exchange response.
pub(crate) const KEY_OFFSET: usize = 110;
pub(crate) const KEY_LEN: usize = 16;
const CRC_OFFSET: usize = KEY_OFFSET + KEY_LEN;
pub(crate) const RESPONSE_LEN: usize = CRC_OFFSET + 2;

/// Prefix written before the encrypted validation request.
pub(crate) const VALIDATION_PREFIX: [u8; 2] = 1u16.to_le_bytes();
/// Bytes of the validation reply before its ciphertext.
pub(crate) const VALIDATION_REPLY_SKIP: usize = 2;
pub(crate) const VALIDATION_OK: u8 = 0x01;

/// SecurityStatus value meaning the TFT already holds a session key.
pub const ALREADY_SECURED: [u8; 1] = [0x01];

/// Whether a SecurityStatus read says the TFT already holds a key.
pub fn is_secured(status: &[u8]) -> bool {
    status == ALREADY_SECURED
}

/// A fresh RSA key pair for one secure exchange.
pub struct KeyExchange {
    /// Boxed: a key pair is large next to everything it is passed around with.
    key: Box<PrivateKey>,
}

impl KeyExchange {
    /// Generate the key pair. Slow on small CPUs; done once per pairing.
    pub fn new<R: TryCryptoRng + ?Sized>(rng: &mut R) -> Result<Self, rsa::Error> {
        Ok(Self {
            key: Box::new(PrivateKey::new(rng, RSA_BITS)?),
        })
    }

    /// Bytes to write to Security ControlPoint: the command and the modulus.
    pub fn request(&self) -> Vec<u8> {
        let modulus = self.key.n_bytes();
        let mut out = Vec::with_capacity(1 + modulus.len());
        out.push(SECURE_EXCHANGE);
        out.extend_from_slice(&modulus);
        out
    }

    /// Decode the DataSource reply into the session key.
    pub fn session_key<R: TryCryptoRng + ?Sized>(
        &self,
        rng: &mut R,
        response: &[u8],
    ) -> Result<SessionKey, Error> {
        if let [status] = response {
            return Err(Error::Rejected(*status));
        }
        // No reply at all, or one of nothing but zeros, is no key: zero
        // decrypts to zero, and the checksum of a zero key is zero too.
        if response.iter().all(|byte| *byte == 0) {
            return Err(Error::Decrypt);
        }
        let precision = self.key.n_bits_precision();
        let c = BoxedUint::from_be_slice(response, precision).map_err(|_| Error::Length {
            expected: RESPONSE_LEN,
            actual: response.len(),
        })?;
        let m = rsa::hazmat::rsa_decrypt_and_check(&*self.key, Some(rng), &c)
            .map_err(|_| Error::Decrypt)?;
        let plain = m.to_be_bytes();
        if plain.len() != RESPONSE_LEN {
            return Err(Error::Length {
                expected: RESPONSE_LEN,
                actual: plain.len(),
            });
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(&plain[KEY_OFFSET..CRC_OFFSET]);
        if crc16_le(&key) != plain[CRC_OFFSET..] {
            return Err(Error::Checksum);
        }
        Ok(SessionKey(key))
    }
}

/// The AES-128 key the TFT issued. Persist it per dash: the TFT keeps one
/// key slot and will not run a new exchange until it is reset.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionKey(pub [u8; KEY_LEN]);

impl core::fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SessionKey(..)")
    }
}

pub(crate) type Enc = ecb::Encryptor<Aes128>;
pub(crate) type Dec = ecb::Decryptor<Aes128>;

impl SessionKey {
    /// Bytes to write to Security ControlPoint to validate the key.
    pub fn validation_request(&self) -> Vec<u8> {
        let crc = crc16_le(&[VALIDATION]);
        let plain = [VALIDATION, crc[0], crc[1]];
        let ct = Enc::new(&self.0.into()).encrypt_padded_vec::<Pkcs7>(&plain);
        let mut out = Vec::with_capacity(VALIDATION_PREFIX.len() + ct.len());
        out.extend_from_slice(&VALIDATION_PREFIX);
        out.extend_from_slice(&ct);
        out
    }

    /// Decode the DataSource reply to validation, returning the TFT's
    /// increment ID.
    pub fn validation_result(&self, reply: &[u8]) -> Result<u32, Error> {
        if let [status] = reply {
            return Err(Error::Rejected(*status));
        }
        let ct = reply.get(VALIDATION_REPLY_SKIP..).ok_or(Error::Length {
            expected: VALIDATION_REPLY_SKIP + 1,
            actual: reply.len(),
        })?;
        // PKCS#7 first, falling back to no padding.
        let plain = Dec::new(&self.0.into())
            .decrypt_padded_vec::<Pkcs7>(ct)
            .or_else(|_| Dec::new(&self.0.into()).decrypt_padded_vec::<NoPadding>(ct))
            .map_err(|_| Error::Decrypt)?;
        match plain.as_slice() {
            [VALIDATION_OK, a, b, c, d, ..] => Ok(u32::from_le_bytes([*a, *b, *c, *d])),
            [status, ..] => Err(Error::Status(*status)),
            [] => Err(Error::Length {
                expected: 5,
                actual: 0,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use std::sync::OnceLock;

    fn exchange() -> &'static KeyExchange {
        static KX: OnceLock<KeyExchange> = OnceLock::new();
        KX.get_or_init(|| KeyExchange::new(&mut rand::rng()).unwrap())
    }

    /// What the TFT would send: padding, key, CRC, RSA-encrypted to our modulus.
    fn tft_response(key: [u8; 16], crc: [u8; 2]) -> Vec<u8> {
        let mut plain = vec![0x5a; KEY_OFFSET];
        plain.extend_from_slice(&key);
        plain.extend_from_slice(&crc);
        let kx = exchange();
        let m = BoxedUint::from_be_slice(&plain, kx.key.n_bits_precision()).unwrap();
        let c = rsa::hazmat::rsa_encrypt(&*kx.key, &m).unwrap();
        c.to_be_bytes().into_vec()
    }

    #[test]
    fn request_is_command_then_unsigned_modulus() {
        let req = exchange().request();
        assert_eq!(req[0], 0x02);
        assert_eq!(req.len(), 1 + RSA_BITS / 8);
        assert_ne!(req[1], 0, "modulus must not carry a sign byte");
    }

    #[test]
    fn decodes_session_key() {
        let key = [7u8; 16];
        let resp = tft_response(key, crc16_le(&key));
        let got = exchange().session_key(&mut rand::rng(), &resp).unwrap();
        assert_eq!(got.0, key);
    }

    #[test]
    fn rejects_bad_crc() {
        let key = [7u8; 16];
        let mut crc = crc16_le(&key);
        crc[0] ^= 1;
        let resp = tft_response(key, crc);
        assert_eq!(
            exchange().session_key(&mut rand::rng(), &resp),
            Err(Error::Checksum)
        );
    }

    #[test]
    fn a_reply_of_zeros_is_no_key() {
        for len in [0, 2, RESPONSE_LEN] {
            assert_eq!(
                exchange().session_key(&mut rand::rng(), &vec![0; len]),
                Err(Error::Decrypt),
                "{len} bytes"
            );
        }
    }

    #[test]
    fn one_byte_reply_is_rejection() {
        assert_eq!(
            exchange().session_key(&mut rand::rng(), &[0x09]),
            Err(Error::Rejected(0x09))
        );
    }

    #[test]
    fn validation_request_layout() {
        let key = SessionKey([3u8; 16]);
        let req = key.validation_request();
        assert_eq!(&req[..2], &[0x01, 0x00]);
        assert_eq!(req.len(), 2 + 16);
        let plain = Dec::new(&key.0.into())
            .decrypt_padded_vec::<Pkcs7>(&req[2..])
            .unwrap();
        assert_eq!(plain, [0x03, 0x40, 0x01]);
    }

    fn encrypt(key: &SessionKey, plain: &[u8]) -> Vec<u8> {
        let mut out = vec![0xaa, 0xbb];
        out.extend(Enc::new(&key.0.into()).encrypt_padded_vec::<Pkcs7>(plain));
        out
    }

    #[test]
    fn validation_success_returns_increment_id() {
        let key = SessionKey([9u8; 16]);
        let reply = encrypt(&key, &[0x01, 0x2a, 0x00, 0x00, 0x00]);
        assert_eq!(key.validation_result(&reply), Ok(42));
    }

    #[test]
    fn validation_failure_returns_status() {
        let key = SessionKey([9u8; 16]);
        let reply = encrypt(&key, &[0x05]);
        assert_eq!(key.validation_result(&reply), Err(Error::Status(0x05)));
    }

    #[test]
    fn secured_status() {
        assert!(is_secured(&[0x01]));
        assert!(!is_secured(&[0x00]));
    }
}
