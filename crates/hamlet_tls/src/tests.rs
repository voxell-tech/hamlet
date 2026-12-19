use std::io::Cursor;
use std::sync::Arc;

use rustls::crypto::ring::sign::any_ecdsa_type;
use rustls::server::ServerConfig;
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::{
    ClientConfig, ClientConnection, Connection, ProtocolVersion,
    ServerConnection,
};

use super::*;

/// Carries the handshake between the two ends in memory, until both
/// are done or one fails.
fn handshake(
    client: ClientConfig,
    server: Arc<ServerConfig>,
) -> Result<ProtocolVersion, rustls::Error> {
    let mut client: Connection =
        ClientConnection::new(Arc::new(client), server_name())?
            .into();
    let mut server: Connection =
        ServerConnection::new(server)?.into();
    for _ in 0..16 {
        for toward_server in [true, false] {
            let (from, to) = match toward_server {
                true => (&mut client, &mut server),
                false => (&mut server, &mut client),
            };
            let mut bytes = Vec::new();
            while from.wants_write() {
                from.write_tls(&mut bytes).unwrap();
            }
            let size = bytes.len() as u64;
            let mut read = Cursor::new(bytes);
            while read.position() < size {
                to.read_tls(&mut read).unwrap();
                to.process_new_packets()?;
            }
        }
        if !client.is_handshaking() && !server.is_handshaking() {
            return Ok(client.protocol_version().unwrap());
        }
    }
    panic!("the handshake did not end");
}

fn unpinned(config: Arc<ClientConfig>) -> ClientConfig {
    Arc::try_unwrap(config).unwrap()
}

#[test]
fn a_client_with_the_servers_pin_talks_on_tls_1_3() {
    let identity = Identity::make().unwrap();
    let client = client_config(&[identity.pin().unwrap()]).unwrap();
    let version = handshake(
        unpinned(client),
        server_config(&identity).unwrap(),
    )
    .unwrap();
    assert_eq!(version, ProtocolVersion::TLSv1_3);
}

#[test]
fn any_one_of_several_pins_names_the_server() {
    let identity = Identity::make().unwrap();
    let other = Identity::make().unwrap().pin().unwrap();
    let client =
        client_config(&[other, identity.pin().unwrap()]).unwrap();
    handshake(unpinned(client), server_config(&identity).unwrap())
        .unwrap();
}

#[test]
fn a_server_whose_key_is_not_pinned_is_refused() {
    let identity = Identity::make().unwrap();
    let stranger = Identity::make().unwrap();
    let client = client_config(&[stranger.pin().unwrap()]).unwrap();
    let refused = handshake(
        unpinned(client),
        server_config(&identity).unwrap(),
    );
    assert!(refused.is_err());
}

#[test]
fn a_client_with_no_pin_trusts_no_server() {
    let identity = Identity::make().unwrap();
    let client = client_config(&[]).unwrap();
    assert!(
        handshake(
            unpinned(client),
            server_config(&identity).unwrap()
        )
        .is_err()
    );
}

#[test]
fn a_certificate_alone_does_not_make_a_server() {
    // It presents the pinned certificate, which anyone has seen, but
    // signs with another key: the handshake's signature gives it
    // away.
    let identity = Identity::make().unwrap();
    let thief = Identity::make().unwrap();
    let signing = any_ecdsa_type(&thief.private_key()).unwrap();
    let forged =
        CertifiedKey::new(vec![identity.certificate()], signing);
    let server = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(forged)));
    let client = client_config(&[identity.pin().unwrap()]).unwrap();
    assert!(handshake(unpinned(client), Arc::new(server)).is_err());
}

#[test]
fn the_server_does_not_speak_tls_1_2() {
    let identity = Identity::make().unwrap();
    let client = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS12])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(
            verifier::Pinned::new(
                vec![identity.pin().unwrap()],
                provider().signature_verification_algorithms,
            ),
        ))
        .with_no_client_auth();
    assert!(
        handshake(client, server_config(&identity).unwrap()).is_err()
    );
}

#[test]
fn a_kept_identity_gives_the_pin_it_was_made_with() {
    let first = Identity::make().unwrap();
    let again = Identity::from_der(
        first.certificate_der().to_vec(),
        first.key_der().to_vec(),
    )
    .unwrap();
    assert_eq!(first.pin().unwrap(), again.pin().unwrap());
}

#[test]
fn a_key_that_is_not_the_certificates_is_refused() {
    let one = Identity::make().unwrap();
    let two = Identity::make().unwrap();
    assert!(
        Identity::from_der(
            one.certificate_der().to_vec(),
            two.key_der().to_vec(),
        )
        .is_err()
    );
}

#[test]
fn a_pin_is_written_and_read_as_43_characters() {
    let pin = Identity::make().unwrap().pin().unwrap();
    let text = pin.to_string();
    assert_eq!(text.len(), 43);
    assert_eq!(text.parse::<Pin>().unwrap(), pin);
    assert_eq!("short".parse::<Pin>(), Err(PinError::Unreadable));
    assert_eq!(
        format!("{text}=").parse::<Pin>(),
        Err(PinError::Unreadable)
    );
}

#[tokio::test]
async fn bytes_cross_a_tcp_connection_through_the_acceptor_and_connector()
 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    let identity = Identity::make().unwrap();
    let acceptor = acceptor(&identity).unwrap();
    let connector = connector(&[identity.pin().unwrap()]).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        let mut hello = [0; 5];
        tls.read_exact(&mut hello).await.unwrap();
        tls.write_all(&hello).await.unwrap();
        tls.shutdown().await.unwrap();
    });
    let tcp = TcpStream::connect(address).await.unwrap();
    let mut tls =
        connector.connect(server_name(), tcp).await.unwrap();
    tls.write_all(b"hello").await.unwrap();
    let mut back = [0; 5];
    tls.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"hello");
    serving.await.unwrap();
}
