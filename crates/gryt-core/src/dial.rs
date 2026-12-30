use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinSet;

// RFC 8305: the next address starts after this, so a dead IPv6 route costs 250 ms rather than the whole timeout.
const STAGGER: Duration = Duration::from_millis(250);

pub async fn connect(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs = interleave(tokio::net::lookup_host((host, port)).await?.collect());
    race(addrs, STAGGER, TcpStream::connect).await
}

// IPv6 and IPv4 take turns, starting with the resolver's first family and keeping its order within each.
fn interleave(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let six_first = addrs.first().is_some_and(SocketAddr::is_ipv6);
    let (six, four): (Vec<_>, Vec<_>) = addrs.into_iter().partition(SocketAddr::is_ipv6);
    let (mut a, mut b) = if six_first { (six.into_iter(), four.into_iter()) } else { (four.into_iter(), six.into_iter()) };
    let mut out = Vec::new();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

async fn race<T, F>(addrs: Vec<SocketAddr>, stagger: Duration, dial: impl Fn(SocketAddr) -> F) -> io::Result<T>
where
    T: Send + 'static,
    F: Future<Output = io::Result<T>> + Send + 'static,
{
    let mut pending = JoinSet::new();
    let mut next = addrs.into_iter();
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address");
    loop {
        if let Some(a) = next.next() {
            pending.spawn(dial(a));
        } else if pending.is_empty() {
            return Err(last);
        }
        let done = if next.len() > 0 { tokio::time::timeout(stagger, pending.join_next()).await.ok().flatten() } else { pending.join_next().await };
        match done {
            Some(Ok(Ok(won))) => return Ok(won),
            Some(Ok(Err(e))) => last = e,
            Some(Err(e)) => last = io::Error::other(e),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn families_take_turns_from_the_first_one() {
        let got = interleave(vec![at("[::1]:1"), at("[::2]:1"), at("1.1.1.1:1"), at("2.2.2.2:1")]);
        assert_eq!(got, vec![at("[::1]:1"), at("1.1.1.1:1"), at("[::2]:1"), at("2.2.2.2:1")]);
        assert_eq!(interleave(vec![at("1.1.1.1:1"), at("[::1]:1")]), vec![at("1.1.1.1:1"), at("[::1]:1")]);
        assert!(interleave(Vec::new()).is_empty());
    }

    #[tokio::test]
    async fn a_hanging_first_address_costs_one_stagger_and_not_the_timeout() {
        let started = std::time::Instant::now();
        let dial = |a: SocketAddr| async move {
            if a.is_ipv6() {
                std::future::pending::<()>().await;
            }
            Ok(a)
        };
        let won = race(vec![at("[::1]:1"), at("1.1.1.1:1")], Duration::from_millis(50), dial).await.unwrap();
        assert_eq!(won, at("1.1.1.1:1"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn a_refused_address_moves_on_at_once_and_all_failing_says_why() {
        let dial = |a: SocketAddr| async move { if a.port() == 1 { Err(io::Error::from(io::ErrorKind::ConnectionRefused)) } else { Ok(a) } };
        let started = std::time::Instant::now();
        assert_eq!(race(vec![at("1.1.1.1:1"), at("2.2.2.2:2")], Duration::from_secs(30), dial).await.unwrap(), at("2.2.2.2:2"));
        assert!(started.elapsed() < Duration::from_secs(5));
        let all = race(vec![at("1.1.1.1:1")], Duration::from_secs(30), dial).await.unwrap_err();
        assert_eq!(all.kind(), io::ErrorKind::ConnectionRefused);
        assert_eq!(race(Vec::new(), STAGGER, dial).await.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[tokio::test]
    async fn it_reaches_a_local_listener() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(connect("127.0.0.1", port).await.is_ok());
    }
}
