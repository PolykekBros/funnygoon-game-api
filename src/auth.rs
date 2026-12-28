use rand::Rng;
use sha2::{Digest, Sha256};

/// Hash a token for storage. Tokens are high-entropy random strings, so a plain
/// SHA-256 (no per-user salt needed) is sufficient and fast to verify.
pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Generate a URL-safe random bearer token (host or player reconnect).
pub fn generate_token() -> String {
    let bytes: [u8; 24] = rand::rng().random();
    hex::encode(bytes)
}

/// Generate a short, human-friendly room code (uppercase, no ambiguous chars).
pub fn generate_room_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..4)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}
