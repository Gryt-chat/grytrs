use std::io;
use std::time::Duration;

use crate::sfu::AudioUdp;
use crate::video_seal::Session;

const CLEAR: usize = 8;
const FROM_SFU: usize = 4 + CLEAR;
const PROBE: u8 = 2;
const PING: u8 = 1;
const PONG: u8 = 2;
const EVERY: Duration = Duration::from_millis(500);

fn pong(clear: &[u8], secret: &[u8]) -> Option<[u8; 7]> {
    let ping = clear.get(5)? & PROBE != 0 && secret.len() == 5 && secret[0] == PING;
    ping.then(|| [PONG, secret[1], secret[2], secret[3], secret[4], 0, 0])
}

// The SFU sends a member video over UDP only once their audio address has answered its ping, so a caller with no microphone still needs this.
pub async fn hold(udp: AudioUdp, mut proven: impl FnMut()) -> io::Result<()> {
    let bad = |what: &str| io::Error::other(what.to_string());
    let to = udp.addrs.first().ok_or_else(|| bad("the audio offer has no address"))?;
    let to = tokio::net::lookup_host(to).await?.next().ok_or_else(|| bad("the audio address doesn't resolve"))?;
    let mut session = Session::new(udp.session, &udp.key).ok_or_else(|| bad("the audio offer's key is unusable"))?;
    let socket = tokio::net::UdpSocket::bind(crate::video_link::local_for(to)).await?;
    let mut tick = tokio::time::interval(EVERY);
    let mut buf = vec![0u8; 2048];
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let b = session.seal(&[1, 0, 0, 0, 0, 0, 0, 0], &[]).ok_or_else(|| bad("the audio session ran out of packets"))?;
                let _ = socket.send_to(&b, to).await;
            }
            got = socket.recv_from(&mut buf) => {
                let Ok((n, from)) = got else { continue };
                if from != to {
                    continue;
                }
                let Some((clear, secret)) = session.open(&buf[..n], FROM_SFU) else { continue };
                if let Some(answer) = pong(&clear, &secret)
                    && let Some(b) = session.seal(&[1, PROBE, 0, 0, 0, 0, 0, 0], &answer)
                {
                    let _ = socket.send_to(&b, to).await;
                    proven();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_ping_is_answered() {
        let clear = [0, 0, 0, 0, 1, PROBE, 0, 0, 0, 0, 0, 0];
        assert_eq!(pong(&clear, &[PING, 1, 2, 3, 4]), Some([PONG, 1, 2, 3, 4, 0, 0]));
        assert_eq!(pong(&clear, &[PONG, 1, 2, 3, 4]), None);
        assert_eq!(pong(&[0; 12], &[PING, 1, 2, 3, 4]), None);
        assert_eq!(pong(&clear, &[]), None);
    }
}
