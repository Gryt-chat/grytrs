//! One end of the video hub's plain UDP session: frames and requests out, sealed; pieces and the
//! SFU's keyframe requests in, opened. Reassembly is `video_assembly.rs`'s job, not this one's.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;

use crate::sfu::AudioUdp;
use crate::video_seal::Session;
use crate::video_wire::{self, Header, HEADER, SENDER_BYTES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// A piece from another member, header and payload, sender id taken off.
    Piece { sender: u32, bytes: Vec<u8> },
    /// A viewer wants a keyframe of this track of ours.
    KeyframeAsked { track: u8 },
    /// What our viewers draw of this track and how it reaches them, summed by the SFU.
    Demanded { track: u8, watchers: u8, demand: video_wire::Demand },
}

/// The SFU learns our address only from a sealed packet, so a viewer on a new network must send one.
const KEEP_ALIVE: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct VideoLink {
    socket: Arc<UdpSocket>,
    to: SocketAddr,
    route: Arc<std::net::UdpSocket>,
    session: Arc<Mutex<Session>>,
    kept: Arc<Mutex<(Option<Instant>, Option<IpAddr>)>>,
}

impl VideoLink {
    /// Binds a socket for the offer's first address and says hello, which is what joins the hub.
    /// Not connected, so the OS picks the source address per packet and a new network just works.
    pub async fn open(offer: &AudioUdp) -> io::Result<VideoLink> {
        let to = offer.addrs.first().ok_or_else(|| io::Error::other("the video offer has no address"))?;
        let session = Session::new(offer.session, &offer.key).ok_or_else(|| io::Error::other("the video offer's key is unusable"))?;
        let to = tokio::net::lookup_host(to).await?.next().ok_or_else(|| io::Error::other("the video address doesn't resolve"))?;
        let socket = UdpSocket::from_std(bind_with_room(to.is_ipv6())?)?;
        let route = Arc::new(std::net::UdpSocket::bind(if to.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" })?);
        let link = VideoLink { socket: Arc::new(socket), to, route, session: Arc::new(Mutex::new(session)), kept: Arc::default() };
        link.keep_alive().await?;
        Ok(link)
    }

    /// Call every quarter second or so: a hello every two, and one at once when the route's local address changes.
    pub async fn keep_alive(&self) -> io::Result<()> {
        let here = self.route.connect(self.to).and_then(|()| self.route.local_addr()).ok().map(|a| a.ip());
        let due = {
            let mut k = self.kept.lock().expect("keep-alive");
            let due = here != k.1 || k.0.is_none_or(|t| t.elapsed() >= KEEP_ALIVE);
            if due {
                *k = (Some(Instant::now()), here);
            }
            due
        };
        if due { self.hello().await } else { Ok(()) }
    }

    /// A keyframe request for nobody: the SFU joins us on it and passes it nowhere. Also keeps a NAT open.
    pub async fn hello(&self) -> io::Result<()> {
        self.request(&video_wire::keyframe_request(0, 0)).await
    }

    /// Cuts one encoded frame into pieces and sends them all. Returns how many went.
    pub async fn send_frame(&self, head: Header, data: &[u8]) -> io::Result<usize> {
        let pieces = video_wire::split(head, data).ok_or_else(|| io::Error::other("a frame past 1024 pieces"))?;
        for p in &pieces {
            self.send(&p[..HEADER], &p[HEADER..]).await?;
        }
        Ok(pieces.len())
    }

    /// A keyframe, resend or layers request. Anything after the 16-byte header goes sealed.
    pub async fn request(&self, req: &[u8]) -> io::Result<()> {
        self.send(&req[..HEADER], &req[HEADER..]).await
    }

    async fn send(&self, clear: &[u8], secret: &[u8]) -> io::Result<()> {
        let sealed = self.session.lock().expect("video seal").seal(clear, secret);
        let sealed = sealed.ok_or_else(|| io::Error::other("the session's counter ran out"))?;
        self.socket.send_to(&sealed, self.to).await.map(|_| ())
    }

    /// The next datagram that opens and means something. Forgeries, replays and noise are skipped.
    pub async fn recv(&self) -> io::Result<Incoming> {
        let mut buf = vec![0u8; 2048];
        loop {
            let (n, from) = self.socket.recv_from(&mut buf).await?;
            if from != self.to {
                continue;
            }
            let opened = self.session.lock().expect("video seal").open(&buf[..n], SENDER_BYTES + HEADER);
            if let Some(incoming) = opened.and_then(|(clear, secret)| sort(clear, secret)) {
                return Ok(incoming);
            }
        }
    }
}

fn sort(clear: Vec<u8>, secret: Vec<u8>) -> Option<Incoming> {
    let mut forwarded = clear;
    forwarded.extend_from_slice(&secret);
    if let Some(track) = video_wire::asked_for_keyframe(&forwarded) {
        return Some(Incoming::KeyframeAsked { track });
    }
    if let Some((track, watchers, demand)) = video_wire::demanded(&forwarded) {
        return Some(Incoming::Demanded { track, watchers, demand });
    }
    let sender = u32::from_be_bytes(forwarded[..SENDER_BYTES].try_into().ok()?);
    let bytes = forwarded.split_off(SENDER_BYTES);
    (sender != 0 && Header::parse(&bytes).is_some()).then_some(Incoming::Piece { sender, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_wire::Codec;

    fn piece() -> Vec<u8> {
        let head = Header { keyframe: true, track: 1, codec: Codec::H264 as u8, frame: 3, piece: 0, pieces: 1, layer: 0, timestamp: 0 };
        video_wire::split(head, &[7; 20]).unwrap().remove(0)
    }

    #[test]
    fn a_forwarded_piece_is_sorted_with_its_sender() {
        let p = piece();
        let got = sort([&5u32.to_be_bytes()[..], &p[..HEADER]].concat(), p[HEADER..].to_vec());
        assert_eq!(got, Some(Incoming::Piece { sender: 5, bytes: p }));
    }

    #[test]
    fn the_sfus_keyframe_request_is_sorted_as_one() {
        let got = sort([&[0u8; 4][..], &video_wire::keyframe_request(5, 2)].concat(), Vec::new());
        assert_eq!(got, Some(Incoming::KeyframeAsked { track: 2 }));
    }

    #[tokio::test]
    async fn a_hello_on_open_then_none_until_the_interval() {
        let sfu = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sfu.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let offer = AudioUdp { addrs: vec![sfu.local_addr().unwrap().to_string()], session: 9, key: "A".repeat(43) + "=" };
        let link = VideoLink::open(&offer).await.unwrap();
        link.keep_alive().await.unwrap();
        let mut buf = [0u8; 2048];
        assert!(sfu.recv(&mut buf).is_ok());
        assert!(sfu.recv(&mut buf).is_err(), "a second hello inside the interval");
        link.kept.lock().unwrap().0 = Some(Instant::now() - KEEP_ALIVE);
        link.keep_alive().await.unwrap();
        assert!(sfu.recv(&mut buf).is_ok());
    }

    #[test]
    fn noise_and_a_piece_from_sender_zero_are_dropped() {
        assert_eq!(sort(vec![0; SENDER_BYTES + HEADER], vec![1, 2]), None);
        let p = piece();
        assert_eq!(sort([&[0u8; 4][..], &p[..HEADER]].concat(), p[HEADER..].to_vec()), None);
    }
}

/// A keyframe lands as a few hundred pieces at once, and Windows' default receive buffer holds a few dozen.
const SOCKET_BUFFER: usize = 8 << 20;

fn bind_with_room(v6: bool) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, any) = if v6 { (Domain::IPV6, "[::]:0") } else { (Domain::IPV4, "0.0.0.0:0") };
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
    socket.set_nonblocking(true)?;
    socket.bind(&any.parse::<std::net::SocketAddr>().map_err(io::Error::other)?.into())?;
    Ok(socket.into())
}
