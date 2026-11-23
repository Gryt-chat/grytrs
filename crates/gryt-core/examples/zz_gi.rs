use openmls::prelude::tls_codec::Deserialize;
use openmls::prelude::*;
fn main() {
    let h = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let h = h.trim();
    let b: Vec<u8> = (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect();
    let mut s = b.as_slice();
    let r = MlsMessageIn::tls_deserialize(&mut s);
    println!("{:?} left={} of {}", r.as_ref().err(), s.len(), b.len());
}
