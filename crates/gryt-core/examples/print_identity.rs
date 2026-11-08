//! Prints a fresh identity as JSON, for the conformance check in conformance/.
use gryt_core::identity::{Identity, LOCAL_SUB_PREFIX};

fn main() {
    let id = Identity::generate();
    let jwk = id.public_jwk();
    println!(
        r#"{{"crv":"{}","kty":"{}","x":"{}","y":"{}","subject":"{}","thumbprint":"{}","prefix":"{}"}}"#,
        jwk.crv,
        jwk.kty,
        jwk.x,
        jwk.y,
        id.subject(),
        jwk.thumbprint(),
        LOCAL_SUB_PREFIX
    );
}
