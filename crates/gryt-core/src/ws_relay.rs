use std::io;
use std::sync::Mutex;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::OnceCell;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{header, StatusCode};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::accept_hdr_async;

static PENDING: Mutex<Option<(String, String)>> = Mutex::new(None);
static PORT: OnceCell<u16> = OnceCell::const_new();
const HANDSHAKE: std::time::Duration = std::time::Duration::from_secs(10);

pub async fn local_url(target: &str) -> io::Result<String> {
    let mut token = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut token);
    let path = format!("/audio-ws/{}", token.iter().map(|b| format!("{b:02x}")).collect::<String>());
    *PENDING.lock().expect("relay target") = Some((path.clone(), target.to_string()));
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
    Ok(format!("ws://127.0.0.1:{port}{path}"))
}

fn claim(request: &Request) -> Option<String> {
    let mut pending = PENDING.lock().expect("relay target");
    let wanted = pending.as_ref().is_some_and(|(path, _)| request.uri().path() == path) && !request.headers().contains_key(header::ORIGIN);
    wanted.then(|| pending.take().map(|(_, target)| target)).flatten()
}

async fn bridge(tcp: tokio::net::TcpStream) {
    let mut target = None;
    let check = |request: &Request, response: Response| match claim(request) {
        Some(t) => {
            target = Some(t);
            Ok(response)
        }
        None => {
            let mut refused = ErrorResponse::new(None);
            *refused.status_mut() = StatusCode::FORBIDDEN;
            Err(refused)
        }
    };
    let Ok(Ok(near)) = tokio::time::timeout(HANDSHAKE, accept_hdr_async(tcp, check)).await else { return };
    let Some(target) = target else { return };
    let Ok(Ok((far, _))) = tokio::time::timeout(HANDSHAKE, crate::tls::ws_connect(target, false)).await else { return };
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
    use tokio_tungstenite::connect_async;

    #[tokio::test]
    async fn only_the_engine_gets_through_once_and_packets_cross_both_ways() {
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
        let port = url.split('/').nth(2).unwrap();
        assert!(connect_async(format!("ws://{port}/audio-ws")).await.is_err());
        let mut from_a_page = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url.as_str()).unwrap();
        from_a_page.headers_mut().insert(header::ORIGIN, "https://example.com".parse().unwrap());
        assert!(connect_async(from_a_page).await.is_err());
        let (mut engine, _) = connect_async(url.as_str()).await.unwrap();
        assert!(connect_async(url.as_str()).await.is_err());
        engine.send(Message::Binary(vec![1, 2, 3].into())).await.unwrap();
        assert_eq!(engine.next().await.unwrap().unwrap(), Message::Binary(vec![9, 9].into()));
        let (got, uri) = sfu.await.unwrap();
        assert_eq!(got, Message::Binary(vec![1, 2, 3].into()));
        assert_eq!(uri, "/audio-ws?ticket=t");
    }
}
