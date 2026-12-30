use super::super::{Result, VoiceError};
use aes::{
    Aes256,
    cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7},
};
use cbc::Decryptor;
use zeroize::Zeroize;

const MAX_ENCRYPTED_SIZE: usize = 512 * 1024 * 1024;
const FORMAT_KEY: [u8; 32] = [
    0x9a, 0xce, 0x85, 0xbf, 0x9f, 0x6e, 0x4c, 0xde, 0x2f, 0x5a, 0xd2, 0xff, 0xf3, 0x8b, 0xeb, 0xcf,
    0x8e, 0x85, 0x36, 0x87, 0x49, 0xf2, 0x94, 0xe9, 0xef, 0x99, 0xc1, 0xd7, 0x54, 0x28, 0x12, 0xfe,
];

fn validate(iv: &[u8], input: &[u8]) -> Result<()> {
    if iv.len() != 16
        || input.is_empty()
        || !input.len().is_multiple_of(16)
        || input.len() > MAX_ENCRYPTED_SIZE
    {
        return Err(VoiceError::new("Invalid encrypted Flat archive"));
    }
    Ok(())
}

fn decode_with_key(secret: &[u8; 32], iv: &[u8], input: &[u8]) -> Result<Vec<u8>> {
    validate(iv, input)?;
    let decryptor = Decryptor::<Aes256>::new_from_slices(secret, iv)
        .map_err(|_| VoiceError::new("Invalid encrypted Flat archive"))?;
    let mut output = input.to_vec();
    match decryptor.decrypt_padded::<Pkcs7>(&mut output) {
        Ok(plaintext) => {
            let length = plaintext.len();
            output.truncate(length);
            Ok(output)
        }
        Err(_) => {
            output.zeroize();
            Err(VoiceError::new(
                "Flat archive decryption failed (invalid padding)",
            ))
        }
    }
}

pub(super) fn decode(iv: &[u8], input: &[u8]) -> Result<Vec<u8>> {
    decode_with_key(&FORMAT_KEY, iv, input)
}
