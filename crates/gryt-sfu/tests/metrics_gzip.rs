use std::io::Read;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const PUBLIC: u16 = 6180;
const CONTROL: u16 = 6181;
const METRICS: u16 = 6182;
const AUDIO_TRANSPORT: u16 = 6183;

async fn scrape(accept_encoding: Option<&str>) -> (String, Vec<u8>) {
    let mut sock = TcpStream::connect(("127.0.0.1", METRICS)).await.unwrap();
    let header = accept_encoding.map(|v| format!("Accept-Encoding: {v}\r\n")).unwrap_or_default();
    sock.write_all(format!("GET /metrics HTTP/1.1\r\nHost: x\r\n{header}Connection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    sock.read_to_end(&mut raw).await.unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    (String::from_utf8(raw[..split].to_vec()).unwrap().to_lowercase(), raw[split..].to_vec())
}

fn without_scrape_counter(body: &str) -> Vec<&str> {
    body.lines().filter(|l| !l.starts_with("promhttp_metric_handler_requests_total")).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gzips_only_when_asked() {
    let env = [
        ("PORT", PUBLIC.to_string()),
        ("SFU_CONTROL_PORT", CONTROL.to_string()),
        ("SFU_CONTROL_HOST", "127.0.0.1".into()),
        ("SFU_METRICS_PORT", METRICS.to_string()),
        ("SFU_METRICS_HOST", "127.0.0.1".into()),
        ("AUDIO_TRANSPORT_PORT", AUDIO_TRANSPORT.to_string()),
        ("ICE_ADVERTISE_IP", "127.0.0.1".into()),
        ("DEBUG", "false".into()),
    ];
    let mut cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    cfg.public_host = "127.0.0.1".into();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;

    let (plain_head, plain) = scrape(None).await;
    let plain = String::from_utf8(plain).unwrap();
    assert!(!plain_head.contains("content-encoding"));
    assert!(plain.contains("gryt_sfu_rooms_active"));

    let (packed_head, packed) = scrape(Some("gzip")).await;
    assert!(packed_head.contains("content-encoding: gzip\r\n"));
    assert!(!packed_head.contains("vary:"));
    let mut unpacked = String::new();
    flate2::read::GzDecoder::new(&packed[..]).read_to_string(&mut unpacked).unwrap();
    assert_eq!(without_scrape_counter(&unpacked), without_scrape_counter(&plain));

    let (identity_head, _) = scrape(Some("gzip, identity")).await;
    assert!(!identity_head.contains("content-encoding"));
}
