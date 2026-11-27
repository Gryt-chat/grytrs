//! The relay for one run, in this process or on another machine. Remotely, `relay --listen` takes a
//! run's arguments over TCP, starts a fresh relay process for it, and passes the offers back.

use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use base64::Engine;
use gryt_sfu::hub::{self, Hub};

use crate::*;

/// Where each client sends ([a, b]) and its [audio, video] sessions.
pub struct Offers {
    pub to: [SocketAddr; 2],
    pub sess: [[Arc<Sess>; 2]; 2],
}

pub struct Relay {
    pub offers: Offers,
    local: Option<(Arc<QuicRelay>, Option<Arc<gryt_sfu::udp::Udp>>)>,
    ctl: Option<BufReader<TcpStream>>,
}

fn start(kv: &HashMap<String, String>) -> (Offers, Arc<QuicRelay>, Option<Arc<gryt_sfu::udp::Udp>>) {
    let quic = kv.get("transport").map(String::as_str) == Some("quic");
    let link = Link::parse(kv);
    let p = |k: &str, d: u16| num(kv, k, d as f64) as u16;
    let port = if quic { p("quic_port", RELAY_QUIC) } else { p("udp_port", RELAY_UDP) };
    let relay = SocketAddr::from(([127, 0, 0, 1], port));
    let ports = if link.active() {
        let seed = num(kv, "seed", 1.0) as u64;
        let pp = [p("proxy_a", PROXY_A), p("proxy_b", PROXY_B)];
        proxy(pp[0], relay, link, seed);
        proxy(pp[1], relay, link, seed + 100);
        pp
    } else {
        [port, port]
    };
    let q = QuicRelay::new(num(kv, "seal", 1.0) != 0.0);
    let udp = if quic {
        let t = transport(kv.get("cc").map_or("cubic", String::as_str), num(kv, "dgbuf", (1 << 20) as f64) as usize, num(kv, "tthresh", 1.125) as f32);
        tokio::spawn(q.clone().serve(quic_server(port, t)));
        None
    } else {
        let u = gryt_sfu::udp::Udp::listen(port, vec!["127.0.0.1".into()]).unwrap();
        tokio::spawn(u.clone().serve());
        Some(u)
    };
    let hubs = [Arc::new(Hub::new(hub::AUDIO)), Arc::new(Hub::new(hub::VIDEO))];
    let offer = |peer: &str| -> [Arc<Sess>; 2] {
        match &udp {
            Some(u) => [Sess::from_offer(&u.offer(&hubs[AUDIO], peer, "room")), Sess::from_offer(&u.offer(&hubs[VIDEO], peer, "room"))],
            None => [q.offer(AUDIO), q.offer(VIDEO)],
        }
    };
    let here = |p| SocketAddr::from(([127, 0, 0, 1], p));
    (Offers { to: ports.map(here), sess: [offer("a"), offer("b")] }, q, udp)
}

fn line(o: &Offers) -> String {
    let s: Vec<String> = o.sess.iter().flatten().map(|s| format!("{}:{}", s.id, base64::engine::general_purpose::STANDARD.encode(s.raw))).collect();
    format!("offers {} {} {}", o.to[0].port(), o.to[1].port(), s.join(" "))
}

fn parse(l: &str, host: IpAddr) -> Offers {
    let w: Vec<&str> = l.split_whitespace().collect();
    assert_eq!(w[0], "offers", "relay said {l}");
    let s: Vec<Arc<Sess>> = w[3..7]
        .iter()
        .map(|x| {
            let (id, k) = x.split_once(':').unwrap();
            Sess::new(id.parse().unwrap(), &base64::engine::general_purpose::STANDARD.decode(k).unwrap().try_into().unwrap())
        })
        .collect();
    let at = |p: &str| SocketAddr::new(host, p.parse().unwrap());
    Offers { to: [at(w[1]), at(w[2])], sess: [[s[0].clone(), s[1].clone()], [s[2].clone(), s[3].clone()]] }
}

impl Relay {
    pub fn open(args: &[String]) -> Relay {
        let kv = kv(args);
        match kv.get("connect") {
            Some(c) => {
                let addr: SocketAddr = c.parse().expect("--connect host:port");
                let mut s = TcpStream::connect(addr).unwrap();
                writeln!(s, "{}", args.iter().filter(|a| !a.starts_with("connect=")).cloned().collect::<Vec<_>>().join(" ")).unwrap();
                let mut ctl = BufReader::new(s);
                let mut l = String::new();
                ctl.read_line(&mut l).unwrap();
                Relay { offers: parse(&l, addr.ip()), local: None, ctl: Some(ctl) }
            }
            None => {
                let (offers, q, u) = start(&kv);
                Relay { offers, local: Some((q, u)), ctl: None }
            }
        }
    }

    /// Datagrams the QUIC relay took in, by kind, less the receiver's three joins; -1 on UDP.
    pub fn got(&mut self) -> [i64; 2] {
        let quic = |q: &QuicRelay| [AUDIO, VIDEO].map(|k| q.got[k].load(Relaxed) as i64 - 3);
        match (&self.local, &mut self.ctl) {
            (Some((q, u)), _) => if u.is_some() { [-1, -1] } else { quic(q) },
            (None, Some(ctl)) => {
                writeln!(ctl.get_mut(), "done").unwrap();
                let mut l = String::new();
                ctl.read_line(&mut l).unwrap();
                let w: Vec<i64> = l.split_whitespace().skip(1).map(|x| x.parse().unwrap()).collect();
                [w[0], w[1]]
            }
            _ => unreachable!(),
        }
    }
}

/// `serve-run <args>`: one run's relay on every address; offers on stdout, counts after "done".
pub async fn serve_run(args: &[String]) {
    let kv = kv(args);
    let (o, q, u) = start(&kv);
    println!("{}", line(&o));
    let mut l = String::new();
    tokio::task::spawn_blocking(move || std::io::stdin().read_line(&mut l)).await.unwrap().unwrap();
    let got = if u.is_some() { [-1, -1] } else { [AUDIO, VIDEO].map(|k| q.got[k].load(Relaxed) as i64 - 3) };
    println!("got {} {}", got[0], got[1]);
}

/// `relay --listen addr:port`: one run at a time, each in a fresh process so every port is free again.
pub fn listen(addr: &str, ports: &[String]) {
    let l = TcpListener::bind(addr).expect("--listen addr:port");
    eprintln!("relay: control on {addr}");
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        let mut ctl = BufReader::new(s);
        let mut args = String::new();
        if ctl.read_line(&mut args).is_err() {
            continue;
        }
        eprintln!("relay: run {}", args.trim());
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("serve-run")
            .args(args.split_whitespace())
            .args(ports)
            .arg("bind=any")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let pass = |from: &mut BufReader<_>| {
            let mut l = String::new();
            from.read_line(&mut l).ok();
            l
        };
        let offers = pass(&mut out);
        let _ = ctl.get_mut().write_all(offers.as_bytes());
        let mut done = String::new();
        let _ = ctl.read_line(&mut done);
        let _ = writeln!(child.stdin.as_mut().unwrap(), "done");
        let got = pass(&mut out);
        let _ = ctl.get_mut().write_all(got.as_bytes());
        let _ = child.kill();
        let _ = child.wait();
    }
}
