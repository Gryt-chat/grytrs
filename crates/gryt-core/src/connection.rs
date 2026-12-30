use crate::trf;

pub const GAVE_UP_MS: i64 = 8_000;

pub fn gave_up(server_name: &str) -> String {
    trf!("Gave up reconnecting to {server}. Open it to try again.", server = server_name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_the_server() {
        assert_eq!(super::gave_up("Bokhylla"), "Gave up reconnecting to Bokhylla. Open it to try again.");
    }
}
