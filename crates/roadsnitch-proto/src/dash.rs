//! The TFT's half of the link, for a stand-in dash on the desk: the
//! answers the bike gives to what [`crate::security`], [`crate::assignment`]
//! and [`crate::screen`] send. Where the bike's exact bytes are unknown (the
//! padding of its key reply, the two bytes before its validation reply),
//! this sends what the phone side accepts and says so.

use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyInit};
use alloc::vec::Vec;
use rsa::rand_core::CryptoRng;
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PublicKey};

use crate::Error;
use crate::assignment::{ASSIGN_FUNCTION, END, REGISTER_COLOR};
use crate::checksum::crc16_le;
use crate::inbound::Function;
use crate::screen::Color;
use crate::security::{
    ALREADY_SECURED, Dec, Enc, KEY_LEN, KEY_OFFSET, RESPONSE_LEN, SECURE_EXCHANGE, SessionKey,
    VALIDATION, VALIDATION_OK, VALIDATION_PREFIX,
};

/// The exponent the phone's key pair uses (`docs/protocol.md`): the request
/// carries only the modulus.
const EXPONENT: u32 = 65537;

/// SecurityStatus when the key slot is empty. The bike's value is not
/// recorded; anything but [`ALREADY_SECURED`] means empty to the phone.
pub const NOT_SECURED: [u8; 1] = [0x00];

/// Assignment and receipt status for success.
const OK: u8 = 0x01;

/// The SecurityStatus value for a dash that does or does not hold a key.
pub fn security_status(secured: bool) -> [u8; 1] {
    if secured {
        ALREADY_SECURED
    } else {
        NOT_SECURED
    }
}

/// Answer a secure-exchange write: a fresh session key, and the DataSource
/// reply carrying it, raw-RSA encrypted to the phone's modulus. Padding
/// bytes are zero.
pub fn key_exchange_reply<R: CryptoRng + ?Sized>(
    rng: &mut R,
    request: &[u8],
) -> Result<(SessionKey, Vec<u8>), Error> {
    let modulus = match request {
        [SECURE_EXCHANGE, modulus @ ..] if !modulus.is_empty() => modulus,
        [other, ..] => {
            return Err(Error::Unknown {
                field: "security command",
                value: *other,
            });
        }
        [] => {
            return Err(Error::Length {
                expected: 1,
                actual: 0,
            });
        }
    };
    let n = BoxedUint::from_be_slice_vartime(modulus);
    let e = BoxedUint::from_be_slice_vartime(&EXPONENT.to_be_bytes());
    let public = PublicKey::new(n, e).map_err(|_| Error::Length {
        expected: RESPONSE_LEN,
        actual: modulus.len(),
    })?;
    let mut key = [0u8; KEY_LEN];
    rng.fill_bytes(&mut key);
    let mut plain = [0u8; RESPONSE_LEN];
    plain[KEY_OFFSET..KEY_OFFSET + KEY_LEN].copy_from_slice(&key);
    plain[KEY_OFFSET + KEY_LEN..].copy_from_slice(&crc16_le(&key));
    let precision = public.n_bits_precision();
    let m = BoxedUint::from_be_slice(&plain, precision).map_err(|_| Error::Length {
        expected: RESPONSE_LEN,
        actual: modulus.len(),
    })?;
    let c = rsa::hazmat::rsa_encrypt(&public, &m).map_err(|_| Error::Decrypt)?;
    Ok((SessionKey(key), c.to_be_bytes().into_vec()))
}

/// Answer a validation write: the reply carrying `increment`, if the phone
/// proved it holds `key`; a one-byte rejection otherwise.
pub fn validation_reply(key: &SessionKey, request: &[u8], increment: u32) -> Vec<u8> {
    let proved = request
        .strip_prefix(&VALIDATION_PREFIX)
        .and_then(|ct| Dec::new(&key.0.into()).decrypt_padded_vec::<Pkcs7>(ct).ok())
        .is_some_and(|plain| {
            let crc = crc16_le(&[VALIDATION]);
            plain == [VALIDATION, crc[0], crc[1]]
        });
    if !proved {
        return alloc::vec![REJECTED];
    }
    let mut plain = alloc::vec![VALIDATION_OK];
    plain.extend_from_slice(&increment.to_le_bytes());
    // The phone skips the first two bytes; the bike's are not recorded.
    let mut out = VALIDATION_PREFIX.to_vec();
    out.extend(Enc::new(&key.0.into()).encrypt_padded_vec::<Pkcs7>(&plain));
    out
}

/// The one-byte reply refusing a security request.
pub const REJECTED: u8 = 0x02;

/// Answer an AssignmentControl write: a success result echoing its command
/// and request ID, or none for the end of assignments (the bike sends none)
/// and for writes too short to carry an ID.
pub fn assignment_result(write: &[u8]) -> Option<Vec<u8>> {
    if write == END {
        return None;
    }
    match *write {
        [command @ (ASSIGN_FUNCTION | REGISTER_COLOR), lo, hi, ..] => {
            Some(alloc::vec![command, lo, hi, OK])
        }
        _ => None,
    }
}

/// Read a colour registration from AssignmentControl: the slot and its RGB.
pub fn color_registration(write: &[u8]) -> Option<(Color, [u8; 3])> {
    match *write {
        [REGISTER_COLOR, _, _, color, r, g, b] => Some((Color::try_from(color).ok()?, [r, g, b])),
        _ => None,
    }
}

/// The receipt for a DataCommunication ControlPoint write, echoing its
/// command and request ID.
pub fn receipt(write: &[u8]) -> Option<[u8; 3]> {
    match *write {
        [command, id, ..] => Some([command, id, OK]),
        _ => None,
    }
}

/// The FunctionNotificationSource notification for a press.
pub fn function(f: Function) -> [u8; 1] {
    [f as u8]
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::security::{KeyExchange, is_secured};
    use crate::{assignment, inbound, screen};

    #[test]
    fn pairs_and_validates_with_the_phone_side() {
        let mut rng = rand::rng();
        let kx = KeyExchange::new(&mut rng).unwrap();
        let (dash_key, reply) = key_exchange_reply(&mut rng, &kx.request()).unwrap();
        let phone_key = kx.session_key(&mut rng, &reply).unwrap();
        assert_eq!(phone_key, dash_key);

        let answer = validation_reply(&dash_key, &phone_key.validation_request(), 42);
        assert_eq!(phone_key.validation_result(&answer), Ok(42));
    }

    #[test]
    fn refuses_a_key_it_did_not_issue() {
        let theirs = SessionKey([1; 16]);
        let ours = SessionKey([2; 16]);
        let answer = validation_reply(&ours, &theirs.validation_request(), 1);
        assert_eq!(answer, [REJECTED]);
        assert_eq!(
            theirs.validation_result(&answer),
            Err(Error::Rejected(REJECTED))
        );
    }

    #[test]
    fn refuses_other_requests() {
        let mut rng = rand::rng();
        assert!(key_exchange_reply(&mut rng, &[]).is_err());
        assert!(key_exchange_reply(&mut rng, &[VALIDATION, 1, 2]).is_err());
        assert!(key_exchange_reply(&mut rng, &[SECURE_EXCHANGE, 0xff]).is_err());
    }

    #[test]
    fn status_reads_as_the_phone_expects() {
        assert!(is_secured(&security_status(true)));
        assert!(!is_secured(&security_status(false)));
    }

    #[test]
    fn every_assignment_gets_an_accepted_result_but_the_end() {
        let writes = assignment::setup_writes(true);
        assert!(!writes.is_empty());
        for w in &writes {
            let r = inbound::assignment_result(&assignment_result(w).unwrap()).unwrap();
            assert!(r.ok());
            assert_eq!(r.request_id.to_le_bytes(), w[1..3]);
        }
        assert_eq!(assignment_result(&END), None);
    }

    #[test]
    fn colour_registrations_read_back() {
        let mut a = assignment::Assignments::new();
        let w = a.color(Color::Orange, [1, 2, 3]);
        assert_eq!(color_registration(&w), Some((Color::Orange, [1, 2, 3])));
        let mut b = assignment::Assignments::new();
        assert_eq!(color_registration(&b.notify(Function::Menu)), None);
        let all = assignment::setup_writes(true);
        assert!(all.iter().filter_map(|w| color_registration(w)).count() > 0);
    }

    #[test]
    fn receipts_and_presses_read_back() {
        let w = screen::request_app_mode(7);
        let r = inbound::receipt(&receipt(&w).unwrap()).unwrap();
        assert_eq!((r.request_id, r.status), (7, OK));
        assert_eq!(receipt(&[1]), None);
        assert_eq!(
            inbound::button(&function(Function::Menu)),
            Ok(Function::Menu)
        );
    }
}
