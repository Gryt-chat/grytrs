use std::io;
use std::sync::Mutex;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::OnceCell;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, connect_async};

static TARGET: Mutex<String> = Mutex::new(String::new());
static PORT: OnceCell<u16> = OnceCell::const_new();

pub async fn local_url(target: &str) -> io::Result<String> {
    *TARGET.lock().expect("relay target") = target.to_string();
    let port = *PORT
        .get_or_try_init(|| async {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let port = listener.local_addr()?.port();
            tokio::spawn(async move {
                while let Ok((tcp, _)) = listener.accept().await {
                    tokio::spawn(bridge(tcp));
                }
            });
            io::Result::Ok(port)
        })
        .await?;
    Ok(format!("ws://127.0.0.1:{port}/audio-ws"))
}

async fn bridge(tcp: tokio::net::TcpStream) {
    let target = TARGET.lock().expect("relay target").clone();
    let Ok(near) = accept_async(tcp).await else { return };
    let Ok((far, _)) = connect_async(target).await else { return };
    let ((mut to_near, mut from_near), (mut to_far, mut from_far)) = (near.split(), far.split());
    loop {
        let sent = tokio::select! {
            m = from_near.next() => pass(m, &mut to_far).await,
            m = from_far.next() => pass(m, &mut to_near).await,
        };
        if !sent {
            break;
        }
    }
}

async fn pass<S: futures_util::Sink<Message> + Unpin>(message: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>, to: &mut S) -> bool {
    match message {
        Some(Ok(Message::Binary(b))) => to.send(Message::Binary(b)).await.is_ok(),
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => false,
        Some(Ok(_)) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn packets_cross_both_ways_and_the_far_side_gets_the_real_url() {
        let sfu = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = format!("ws://{}/audio-ws?ticket=t", sfu.local_addr().unwrap());
        let url = local_url(&target).await.unwrap();
        let sfu = tokio::spawn(async move {
            let path = std::sync::Arc::new(Mutex::new(String::new()));
            let seen = path.clone();
            let check = move |r: &tokio_tungstenite::tungstenite::handshake::server::Request, p| {
                *seen.lock().unwrap() = r.uri().to_string();
                Ok(p)
            };
            let mut ws = tokio_tungstenite::accept_hdr_async(sfu.accept().await.unwrap().0, check).await.unwrap();
            let got = ws.next().await.unwrap().unwrap();
            ws.send(Message::Binary(vec![9, 9].into())).await.unwrap();
            let uri = path.lock().unwrap().clone();
            (got, uri)
        });
        let (mut engine, _) = connect_async(url).await.unwrap();
        engine.send(Message::Binary(vec![1, 2, 3].into())).await.unwrap();
        assert_eq!(engine.next().await.unwrap().unwrap(), Message::Binary(vec![9, 9].into()));
        let (got, uri) = sfu.await.unwrap();
        assert_eq!(got, Message::Binary(vec![1, 2, 3].into()));
        assert_eq!(uri, "/audio-ws?ticket=t");
    }
}
