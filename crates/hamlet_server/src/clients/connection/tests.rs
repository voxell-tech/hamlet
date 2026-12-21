use std::time::Duration;

use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::*;
use crate::app::input::Input;
use crate::clients::Sockets;

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A connection on its own sockets runtime, as the server carries
/// one, whose inputs wait until the test takes them in: a server too
/// busy to take any.
struct Busy {
    client: Client,
    server: Connection,
    inputs: mpsc::UnboundedReceiver<Input>,
    _closing: watch::Sender<bool>,
    _tasks: JoinSet<()>,
    _sockets: Sockets,
}

async fn busy() -> Busy {
    let sockets = Sockets::new().unwrap();
    let (inputs, waiting) = InputSender::pair();
    let (closing, closed) = watch::channel(false);
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let accepted = sockets.handle().spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener)?;
        listener.accept().await.map(|(stream, _)| stream)
    });
    let connecting =
        tokio::spawn(tokio_tungstenite::connect_async(url));
    let mut tasks = JoinSet::new();
    let server = accept(
        Incoming {
            stream: accepted.await.unwrap().unwrap(),
            tls: None,
            pin: None,
        },
        1,
        inputs,
        closed,
        &mut tasks,
        sockets.handle(),
    );
    let (client, _) = connecting.await.unwrap().unwrap();
    Busy {
        client,
        server,
        inputs: waiting,
        _closing: closing,
        _tasks: tasks,
        _sockets: sockets,
    }
}

/// The next frame the client reads, failing when none comes in time.
async fn next(client: &mut Client) -> Message {
    tokio::time::timeout(Duration::from_secs(5), client.next())
        .await
        .expect("the connection went silent")
        .expect("the connection ended")
        .expect("the connection failed")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_server_answers_pings_and_writes_while_messages_wait()
{
    let mut busy = busy().await;
    for i in 0..40 {
        busy.client
            .send(Message::text(format!("{i}")))
            .await
            .unwrap();
    }
    busy.client
        .send(Message::Ping(Vec::new().into()))
        .await
        .unwrap();
    busy.server
        .send
        .try_send(Out::Message("written".into()))
        .unwrap();
    let (mut pong, mut written) = (false, false);
    while !(pong && written) {
        match next(&mut busy.client).await {
            Message::Pong(_) => pong = true,
            Message::Text(text) => {
                written |= text.as_str() == "written";
            }
            _ => {}
        }
    }
    let mut taken = 0;
    while busy.inputs.try_recv().is_ok() {
        taken += 1;
    }
    assert_eq!(taken, 40, "every message waits for the server");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_too_far_ahead_of_a_busy_server_is_closed() {
    let mut busy = busy().await;
    let largest = "x".repeat(LARGEST);
    for _ in 0..=WAITING / LARGEST {
        busy.client
            .send(Message::text(largest.clone()))
            .await
            .unwrap();
    }
    loop {
        if let Message::Close(close) = next(&mut busy.client).await {
            let code = close.map(|close| close.code);
            assert_eq!(code, Some(CloseCode::from(BEHIND)));
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_pins_the_servers_key_talks_in_tls() {
    let identity = hamlet_tls::Identity::make().unwrap();
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let sockets = Sockets::new().unwrap();
    let (inputs, mut waiting) = InputSender::pair();
    let (closing, closed) = watch::channel(false);
    let mut tasks = JoinSet::new();
    let tls = hamlet_tls::acceptor(&identity).unwrap();
    let pin = identity.pin().unwrap();
    let accepting = sockets.handle().spawn(async move {
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        listener.accept().await.map(|(stream, _)| stream)
    });
    let tcp = TcpStream::connect(address).await.unwrap();
    let server = accept(
        Incoming {
            stream: accepting.await.unwrap().unwrap(),
            tls: Some(tls),
            pin: None,
        },
        1,
        inputs,
        closed,
        &mut tasks,
        sockets.handle(),
    );
    let secured = hamlet_tls::connector(&[pin])
        .unwrap()
        .connect(hamlet_tls::server_name(), tcp)
        .await
        .unwrap();
    let (mut client, _) = tokio_tungstenite::client_async(
        format!("wss://{address}"),
        secured,
    )
    .await
    .unwrap();
    client.send(Message::text("hello")).await.unwrap();
    let event =
        tokio::time::timeout(Duration::from_secs(5), waiting.recv())
            .await
            .expect("the message came")
            .expect("an input");
    drop((event, server, closing));
}
