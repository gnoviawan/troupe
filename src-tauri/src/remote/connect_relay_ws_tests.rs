use tokio::net::TcpListener;

use super::*;

async fn listening_on(ip: &str) -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind((ip, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

/// An address that never answers, because the queue of its listener is full. Windows refuses a
/// connection to a full queue, so the tests that use this do not run there.
#[cfg(unix)]
async fn silent_address() -> (TcpListener, Vec<TcpStream>, SocketAddr) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(1).unwrap();
    let addr = listener.local_addr().unwrap();
    let mut queued = Vec::new();
    while let Ok(tcp) = tokio::time::timeout(Duration::from_secs(1), TcpStream::connect(addr)).await {
        queued.push(tcp.unwrap());
    }
    (listener, queued, addr)
}

#[tokio::test]
async fn the_family_of_the_lost_connection_is_dialed_last() {
    if TcpListener::bind("[::1]:0").await.is_err() {
        eprintln!("skipped: this machine has no IPv6 loopback");
        return;
    }
    let (_v4_listener, v4) = listening_on("127.0.0.1").await;
    let (_v6_listener, v6) = listening_on("::1").await;
    for (resolved, avoid, want) in [
        (vec![v6, v4], None, v6),
        (vec![v6, v4], Some(IpFamily::V6), v4),
        (vec![v6, v4], Some(IpFamily::V4), v6),
        (vec![v4, v6], Some(IpFamily::V4), v6),
        (vec![v6], Some(IpFamily::V6), v6),
    ] {
        let (tcp, family) = dial(resolved.clone(), avoid, TCP_DIAL_LIMIT).await.unwrap();
        assert_eq!(tcp.peer_addr().unwrap(), want, "{resolved:?} without {avoid:?}");
        assert_eq!(family, IpFamily::of(&want));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn an_address_that_never_answers_leaves_time_for_the_next_one() {
    let (_listener, _queued, silent) = silent_address().await;
    let (_next_listener, next) = listening_on("127.0.0.1").await;

    let (tcp, _) = dial(vec![silent, next], None, Duration::from_secs(2)).await.unwrap();

    assert_eq!(tcp.peer_addr().unwrap(), next);
}

#[cfg(unix)]
#[tokio::test]
async fn an_address_that_fails_at_once_leaves_its_time_to_the_next_one() {
    let (_listener, _queued, silent) = silent_address().await;
    let (closed, refused) = listening_on("127.0.0.1").await;
    drop(closed);
    let started = std::time::Instant::now();

    let failure = dial(vec![refused, refused, refused, silent], None, Duration::from_secs(1)).await.unwrap_err();

    assert_eq!(failure, "ws tcp connect timed out");
    assert!(started.elapsed() >= Duration::from_millis(900), "{:?}", started.elapsed());
}

#[tokio::test]
async fn a_handshake_that_fails_counts_against_its_ip_family() {
    let (listener, addr) = listening_on("127.0.0.1").await;
    tokio::spawn(async move { drop(listener.accept().await) });
    let route = DialRoute::default();

    assert!(connect_ws(&format!("ws://{addr}/"), &[], &route).await.is_err());

    assert_eq!(route.lost_on(), Some(IpFamily::V4));
}

#[tokio::test]
async fn a_dial_that_reaches_no_address_keeps_the_family_to_avoid() {
    let (listener, addr) = listening_on("127.0.0.1").await;
    drop(listener);
    let route = DialRoute { avoid: Some(IpFamily::V6), ..Default::default() };

    assert!(connect_ws(&format!("ws://{addr}/"), &[], &route).await.is_err());

    assert_eq!(route.lost_on(), Some(IpFamily::V6));
}
