mod middleware;

pub use middleware::{require_auth, require_permission, AuthContext};

use sha2::{Digest, Sha256};

pub fn hash_token(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    hex::encode(digest)
}
