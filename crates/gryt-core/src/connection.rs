//! `connectionToasts.tsx`: what a server that stopped retrying says.

pub const GAVE_UP_MS: i64 = 8_000;

pub fn gave_up(server_name: &str) -> String {
    format!("Gave up reconnecting to {server_name}. Open it to try again.")
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_the_server() {
        assert_eq!(super::gave_up("Bokhylla"), "Gave up reconnecting to Bokhylla. Open it to try again.");
    }
}
