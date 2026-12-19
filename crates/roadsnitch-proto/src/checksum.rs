use crc::{CRC_16_ARC, Crc};

const CRC16: Crc<u16> = Crc::<u16>::new(&CRC_16_ARC);

/// CRC-16/ARC of `data`, little-endian, as the TFT's security service frames it.
pub(crate) fn crc16_le(data: &[u8]) -> [u8; 2] {
    CRC16.checksum(data).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_catalogue_check_value() {
        assert_eq!(CRC16.checksum(b"123456789"), CRC_16_ARC.check);
        assert_eq!(CRC_16_ARC.check, 0xbb3d);
    }

    #[test]
    fn matches_lookup_table() {
        // A table-driven CRC-16/ARC has 320 at index 3, which is the CRC of
        // the single byte 0x03.
        assert_eq!(crc16_le(&[0x03]), 320u16.to_le_bytes());
    }
}
