use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use tokio::net::UdpSocket;

use crate::*;

const SHIM_A: u16 = 5355;
const SHIM_B: u16 = 5356;
const RATE: f64 = 48000.0;
const PERIOD: f64 = 0.5;
const CHIRP: f64 = 0.3;
const F0: f64 = 200.0;
const F1: f64 = 6000.0;

fn chirp(u: f64) -> [f64; 2] {
    if !(0.0..CHIRP).contains(&u) {
        return [0.0; 2];
    }
    let tau = 2.0 * std::f64::consts::PI;
    let (w, k) = (0.5 - 0.5 * (tau * u / CHIRP).cos(), (F1 - F0) / CHIRP);
    [0.3 * w * (tau * (F0 * u + k * u * u / 2.0)).sin(), 0.3 * w * (tau * (F1 * u - k * u * u / 2.0)).sin()]
}

struct Helper {
    child: std::process::Child,
    clock: Arc<Mutex<Option<u64>>>,
    report: Arc<Mutex<String>>,
}

fn helper(path: &str, sess: &Sess, addr: SocketAddr, env: &[(&str, &str)], log: &str, sp: Option<std::sync::mpsc::Sender<String>>) -> Helper {
    let mut child = Command::new(path).envs(env.iter().cloned()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let key = base64::engine::general_purpose::STANDARD.encode(sess.raw);
    writeln!(child.stdin.as_mut().unwrap(), "bitrate 510000\nstart {} {key} 960 {addr}", sess.id).unwrap();
    let (clock, report) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(String::new())));
    let (c, mut logf) = (clock.clone(), std::fs::File::create(log).unwrap());
    let err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for l in BufReader::new(err).lines().map_while(Result::ok) {
            if let Some(ns) = l.strip_prefix("clock ") {
                *c.lock().unwrap() = ns.trim().parse().ok();
            }
            let _ = writeln!(logf, "{l}");
        }
    });
    let (r, out) = (report.clone(), child.stdout.take().unwrap());
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if l.starts_with("r ") {
                *r.lock().unwrap() = l;
            } else if let (Some(tx), true) = (&sp, l.starts_with("sp ")) {
                let _ = tx.send(l);
            }
        }
    });
    Helper { child, clock, report }
}

async fn shim(port: u16, conn: quinn::Connection, sess: [Arc<Sess>; 2], rx: Arc<Mutex<Rx>>) {
    let sock = Arc::new(UdpSocket::from_std(udp_sock(port)).unwrap());
    let to_engine: Arc<Mutex<Option<SocketAddr>>> = Arc::default();
    let (s, c, e) = (sock.clone(), conn.clone(), to_engine.clone());
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        while let Ok((n, from)) = s.recv_from(&mut buf).await {
            *e.lock().unwrap() = Some(from);
            if c.send_datagram(bytes::Bytes::copy_from_slice(&buf[..n])).is_err() {
                SEND_FAIL.fetch_add(1, Relaxed);
            }
        }
    });
    while let Ok(d) = conn.read_datagram().await {
        if d.get(..4) == Some(&sess[VIDEO].id.to_be_bytes()[..]) {
            if let Some((_, p)) = open_forwarded(&sess, &d) {
                on_forwarded(&rx, &p);
            }
        } else if let Some(a) = *to_engine.lock().unwrap() {
            let _ = sock.try_send_to(&d, a);
        }
    }
}

pub async fn run(args: &[String]) {
    now_ns();
    let kv = kv(args);
    let link = Link::parse(&kv);
    let quic = kv.get("transport").map(String::as_str) == Some("quic");
    let (secs, video, mbps) = (num(&kv, "secs", 20.0), num(&kv, "video", 0.0) != 0.0, num(&kv, "vmbps", 10.0));
    let share = num(&kv, "share", 0.0) != 0.0;
    let (path, dir) = (kv["helper"].clone(), kv["out"].clone());
    let t = transport(kv.get("cc").map_or("cubic", String::as_str), num(&kv, "dgbuf", (1 << 20) as f64) as usize, 9.0 / 8.0);

    let mut args = args.to_vec();
    args.push("seal=1".into());
    let mut relay = crate::relay::Relay::open(&args);
    let [to_a, to_b] = relay.offers.to;
    let [sa, sb] = relay.offers.sess.clone();
    let (share_tx, share_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let rx = Arc::new(Mutex::new(Rx { share: share.then_some(share_tx), ..Rx::default() }));
    let (sp_tx, sp_rx) = std::sync::mpsc::channel::<String>();
    let video_sent = Arc::new(AtomicU64::new(0));

    let mut conns = vec![];
    let (eng_a, eng_b) = if quic {
        let (ea, ca) = quic_connect(to_a, t.clone()).await;
        let (eb, cb) = quic_connect(to_b, t.clone()).await;
        tokio::spawn(shim(SHIM_A, ca.clone(), sa.clone(), Arc::default()));
        tokio::spawn(shim(SHIM_B, cb.clone(), sb.clone(), rx.clone()));
        if video {
            let _ = cb.send_datagram(sb[VIDEO].seal(VIDEO, &video_join()).into());
            let (s, c) = (sa[VIDEO].clone(), ca.clone());
            tokio::spawn(send_video(secs + 1.0, mbps, video_sent.clone(), move |p| drop(c.send_datagram(s.seal(VIDEO, p).into()))));
        }
        conns = vec![(ea, ca), (eb, cb)];
        (SocketAddr::from(([127, 0, 0, 1], SHIM_A)), SocketAddr::from(([127, 0, 0, 1], SHIM_B)))
    } else {
        if video || share {
            let vb = UdpClient::new(to_b, sb.clone(), false, rx.clone());
            // tokio's try_send fails until the reactor has seen the new socket writable.
            for _ in 0..3 {
                vb.send(VIDEO, &video_join());
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let va = UdpClient::new(to_a, sa.clone(), false, Arc::default());
            if share {
                let va = va.clone();
                std::thread::spawn(move || {
                    for l in sp_rx {
                        let mut w = l.split_whitespace().skip(1);
                        let (Some(Ok(seq)), Some(Ok(opus))) = (w.next().map(str::parse::<u16>), w.next().map(|b| base64::engine::general_purpose::STANDARD.decode(b))) else { continue };
                        let mut p = vec![2, 1, 0x81, 5, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
                        p[4..6].copy_from_slice(&seq.to_be_bytes());
                        p.extend_from_slice(&opus);
                        va.send(VIDEO, &p);
                    }
                });
            }
            if video {
                tokio::spawn(send_video(secs + 1.0, mbps, video_sent.clone(), move |p| va.send(VIDEO, p)));
            }
            std::mem::forget(vb);
        }
        (to_a, to_b)
    };
    tokio::time::sleep(Duration::from_millis(300)).await;

    let wav = format!("{dir}/b.wav");
    let mut b = helper(&path, &sb[AUDIO], eng_b, &[("GV_WAV", wav.as_str())], &format!("{dir}/b.log"), None);
    let b_in = Arc::new(Mutex::new(b.child.stdin.take().unwrap()));
    if share {
        let b_in = b_in.clone();
        let mut n: Option<u32> = None;
        let (seq0, unwrap) = (num(&kv, "seq0", 0.0) as u16, num(&kv, "unwrap", 1.0) != 0.0);
        std::thread::spawn(move || {
            for d in share_rx {
                let (sender, piece) = (u32::from_be_bytes(d[..4].try_into().unwrap()), &d[4..]);
                let seq = u16::from_be_bytes([piece[4], piece[5]]).wrapping_add(seq0);
                let m = n.filter(|_| unwrap).map_or(seq as u32, |l| l.wrapping_add(seq.wrapping_sub(l as u16) as i16 as i32 as u32));
                n = Some(m);
                let mut e = (sender | 0x8000_0000).to_be_bytes().to_vec();
                e.extend_from_slice(&[1, 0]);
                e.extend_from_slice(&(m as u16).to_be_bytes());
                e.extend_from_slice(&m.wrapping_mul(120).to_be_bytes());
                e.extend_from_slice(&piece[16..]);
                let _ = writeln!(b_in.lock().unwrap(), "play {}", base64::engine::general_purpose::STANDARD.encode(e));
            }
        });
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let a_env: &[(&str, &str)] = if share { &[] } else { &[("GV_SIGNAL", "chirp")] };
    let mut a = helper(&path, &sa[AUDIO], eng_a, a_env, &format!("{dir}/a.log"), share.then_some(sp_tx));
    if share {
        writeln!(a.child.stdin.as_mut().unwrap(), "share include 1").unwrap();
    }
    tokio::time::sleep(Duration::from_secs_f64(secs)).await;
    let report = b.report.lock().unwrap().clone();
    let _ = writeln!(a.child.stdin.as_mut().unwrap(), "quit");
    let _ = writeln!(b_in.lock().unwrap(), "quit");
    for h in [&mut a, &mut b] {
        let _ = h.child.wait();
    }
    let (ca, cb) = (a.clock.lock().unwrap().unwrap(), b.clock.lock().unwrap().unwrap());
    let concealed: u64 = report.split(" c=").nth(1).unwrap_or("").split(',').filter_map(|x| x.split(':').nth(1)?.trim().parse::<u64>().ok()).sum();
    let _ = relay.got();
    let r = rx.lock().unwrap();
    let path = conns.first().map_or("null".into(), |(_, c)| path_stats(c));
    println!(
        "{{\"transport\":\"{}\",\"loss\":{},\"delay\":{},\"jitter\":{},\"cap\":{},\"video\":{},\"video_sent\":{},\"video_delivered\":{},\"concealed_frames\":{concealed},\"clocks\":[{ca},{cb}],{},\"path\":{path}}}",
        if quic { "quic" } else { "udp" }, link.loss, link.delay, link.jitter, link.cap_mbps, video, video_sent.load(Relaxed), r.video.len(), score(&wav, ca, cb, secs)
    );
}

pub fn analyze(args: &[String]) {
    println!("{{{}}}", score(&args[0], args[1].parse().unwrap(), args[2].parse().unwrap(), args[3].parse().unwrap()));
}

fn read_wav(path: &str) -> Vec<[f64; 2]> {
    let b = std::fs::read(path).unwrap();
    b[44..].chunks_exact(4).map(|c| [i16::from_le_bytes([c[0], c[1]]) as f64 / 32767.0, i16::from_le_bytes([c[2], c[3]]) as f64 / 32767.0]).collect()
}

fn score(wav: &str, clock_a: u64, clock_b: u64, secs: f64) -> String {
    let rx = read_wav(wav);
    let n_chirp = (CHIRP * RATE) as usize;
    let (mut lat, mut snr, mut gaps, mut missing, mut chirps) = (vec![], vec![], 0usize, 0usize, 0usize);
    let search = 500usize;
    let tmpl: Vec<f64> = (0..300).map(|i| chirp((i as f64 + 0.5) / 1000.0).iter().map(|x| x * x).sum::<f64>()).collect();
    for k in 2..((secs - 1.0) / PERIOD) as usize {
        let ts = clock_a as f64 + k as f64 * PERIOD * 1e9;
        let z = (ts - clock_b as f64) / 1e9 * RATE;
        if z < 0.0 || z as usize + (search + 400) * 48 >= rx.len() {
            continue;
        }
        chirps += 1;
        let z0 = z as usize;
        let e: Vec<f64> = (0..search + 300).map(|b| (0..48).map(|i| rx[z0 + b * 48 + i].iter().map(|x| x * x).sum::<f64>()).sum::<f64>()).collect();
        let fit = |l: usize| tmpl.iter().enumerate().map(|(i, h)| h * e[l + i]).sum::<f64>();
        let coarse = (0..search).max_by(|&x, &y| fit(x).total_cmp(&fit(y))).unwrap();
        let rho = |tau: f64| {
            let (mut rs, mut ss, mut rr) = (0.0, 0.0, 0.0);
            let start = z0 as f64 + tau;
            for i in start.ceil() as usize..(start + n_chirp as f64) as usize {
                let s = chirp((i as f64 - start) / RATE);
                for c in 0..2 {
                    rs += rx[i][c] * s[c];
                    ss += s[c] * s[c];
                    rr += rx[i][c] * rx[i][c];
                }
            }
            (rs / (ss * rr).sqrt().max(1e-12), rs / ss.max(1e-12))
        };
        let lo = (coarse as i64 * 48 - 480).max(0);
        let best = (lo..lo + 960).max_by(|&x, &y| rho(x as f64).0.total_cmp(&rho(y as f64).0)).unwrap() as f64;
        let (mut a, mut b) = (best - 1.0, best + 1.0);
        for _ in 0..30 {
            let (m1, m2) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
            if rho(m1).0 > rho(m2).0 { b = m2 } else { a = m1 }
        }
        let tau = (a + b) / 2.0;
        let (r, g) = rho(tau);
        if r < 0.3 {
            missing += 1;
            continue;
        }
        lat.push((z - z0 as f64 + tau) / RATE * 1e3);
        snr.push(10.0 * (r * r / (1.0 - r * r).max(1e-12)).log10());
        let start = z0 as f64 + tau;
        for blk in 0..n_chirp / 120 - 1 {
            let i0 = start.ceil() as usize + blk * 120;
            let (mut want, mut got) = (0.0, 0.0);
            for i in i0..i0 + 120 {
                let s = chirp((i as f64 - start) / RATE);
                want += (g * s[0]).powi(2) + (g * s[1]).powi(2);
                got += rx[i][0].powi(2) + rx[i][1].powi(2);
            }
            if want > 240.0 * (0.03 * g).powi(2) && got < want * 0.01 {
                gaps += 1;
            }
        }
    }
    let q = |v: &[f64], p: f64| {
        let x = pct(v, p);
        if x.is_finite() { format!("{x:.2}") } else { "null".into() }
    };
    format!(
        "\"chirps\":{chirps},\"missing\":{missing},\"m2e_p50\":{},\"m2e_p95\":{},\"m2e_max\":{},\"snr_p50\":{},\"snr_p5\":{},\"snr_min\":{},\"gap_blocks\":{gaps}",
        q(&lat, 0.5), q(&lat, 0.95), q(&lat, 1.0), q(&snr, 0.5), q(&snr, 0.05), q(&snr, 0.0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_a_known_delay_and_a_clean_copy() {
        let (lat, secs) = (0.0372, 5.0);
        let mut b = vec![0u8; 44];
        for i in 0..(secs * RATE) as usize {
            let t = i as f64 / RATE - lat;
            let s = if t < 0.0 { [0.0; 2] } else { chirp(t % PERIOD) };
            for c in s {
                b.extend_from_slice(&((c * 32767.0).round() as i16).to_le_bytes());
            }
        }
        let p = std::env::temp_dir().join("gryt-quicbench-test.wav");
        std::fs::write(&p, b).unwrap();
        let r = score(p.to_str().unwrap(), 1_000_000_000, 1_000_000_000, secs);
        assert!(r.contains("\"m2e_p50\":37.20"), "{r}");
        assert!(r.contains("\"gap_blocks\":0"), "{r}");
    }
}
