//! Authenticated protocol connections, without the window's ECS.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use futures::{SinkExt, StreamExt};
pub use hamlet_protocol::client::discovery::ServerAddress;
use hamlet_protocol::client::{
    AttachedFile, ClientMessage, FileId, Hello, ImageId, PutFile,
    PutFilePart, PutImage, PutImagePart, Reply, ReplyKind, RequestId,
    ServerMessage, State, VERSION,
};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
};

/// A chief's authenticated connection.
pub struct Client(WebSocketStream<MaybeTlsStream<TcpStream>>);

/// What a server answers a hello with, once it accepts the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greeting {
    /// Its state, which this build reads.
    Read,
    /// A state this build cannot read: another build's.
    Unread,
}

async fn hello(address: &ServerAddress) -> Result<Client> {
    let (socket, _) = connect_async(&address.url)
        .await
        .context("Cannot connect to the server")?;
    let mut client = Client(socket);
    client
        .send(ClientMessage::Hello(Hello {
            token: Some(address.token.clone()),
            device: None,
            v: VERSION,
        }))
        .await?;
    Ok(client)
}

/// Connects and reads the server's initial state, past the welcome
/// that comes before it.
pub async fn connect(
    address: &ServerAddress,
) -> Result<(Client, State)> {
    let mut client = hello(address).await?;
    let mut first = client.next().await?;
    if matches!(first, ServerMessage::Welcome(_)) {
        first = client.next().await?;
    }
    match first {
        ServerMessage::State(state) => Ok((client, state)),
        ServerMessage::Fault(fault) => bail!("{}", fault.text),
        _ => bail!("The server sent no state."),
    }
}

/// Connects, and tells whether the server accepts the realm's token
/// and whether this build reads its state, then closes.
pub async fn greet(address: &ServerAddress) -> Result<Greeting> {
    let mut client = hello(address).await?;
    let mut text = client.text().await?;
    let mut message =
        serde_json::from_str::<serde_json::Value>(&text)
            .context("Invalid server message")?;
    // The welcome comes before the state.
    if message["type"].as_str() == Some("welcome") {
        text = client.text().await?;
        message = serde_json::from_str::<serde_json::Value>(&text)
            .context("Invalid server message")?;
    }
    let greeting = match message["type"].as_str() {
        Some("state")
            if serde_json::from_str::<ServerMessage>(&text)
                .is_ok() =>
        {
            Greeting::Read
        }
        Some("state") => Greeting::Unread,
        Some("fault") => bail!(
            "{}",
            message["text"].as_str().unwrap_or("The server refused.")
        ),
        _ => bail!("The server sent no state."),
    };
    client.close().await?;
    Ok(greeting)
}

/// Connects, and waits for the server to refuse a first message that
/// is no hello. Its serve loop answers that as it answers a hello,
/// but without the state, which costs it far more.
pub async fn knock(address: &ServerAddress) -> Result<()> {
    let (mut socket, _) = connect_async(&address.url)
        .await
        .context("Cannot connect to the server")?;
    socket.send(Message::Text("{}".into())).await?;
    let mut client = Client(socket);
    match client.next().await? {
        ServerMessage::Fault(_) => {
            // The server closes it too, and may be first.
            let _ = client.close().await;
            Ok(())
        }
        _ => bail!("The server took a client that said no hello."),
    }
}

impl Client {
    /// Sends one request without retrying it.
    pub async fn send(
        &mut self,
        message: ClientMessage,
    ) -> Result<()> {
        self.0
            .send(Message::Text(
                serde_json::to_string(&message)?.into(),
            ))
            .await?;
        Ok(())
    }

    /// Reads a protocol message.
    pub async fn next(&mut self) -> Result<ServerMessage> {
        serde_json::from_str(&self.text().await?)
            .context("Invalid server message")
    }

    async fn text(&mut self) -> Result<Utf8Bytes> {
        while let Some(message) = self.0.next().await {
            match message? {
                Message::Text(text) => return Ok(text),
                Message::Ping(_) => self.0.flush().await?,
                Message::Close(_) => break,
                _ => {}
            }
        }
        bail!("The server closed the connection.")
    }

    /// Waits for this request's reply, leaving unrelated messages out
    /// of the result.
    pub async fn request(
        &mut self,
        id: &RequestId,
        message: ClientMessage,
    ) -> Result<ServerMessage> {
        self.send(message).await?;
        loop {
            let message = self.next().await?;
            if matches!(message, ServerMessage::Fault(_))
                || message.to() == Some(id)
            {
                return Ok(message);
            }
        }
    }

    /// Closes the connection without stopping any agent.
    pub async fn close(&mut self) -> Result<()> {
        self.0.close(None).await?;
        Ok(())
    }
}

/// The most bytes of an image one part carries.
const PART: usize = 512 * 1024;

/// Sends the image file at `path` over a connection of its own, so
/// the stream of a chat is left alone, and returns the id it is kept
/// under.
pub async fn upload_image(
    address: &ServerAddress,
    path: &Path,
) -> Result<ImageId> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Cannot read {}", path.display()))?;
    let (mut client, _) = connect(address).await?;
    let id = RequestId::new();
    let begun = client
        .request(
            &id,
            ClientMessage::PutImage(PutImage {
                id: id.clone(),
                size: bytes.len() as u64,
            }),
        )
        .await?;
    let upload = match begun {
        ServerMessage::Reply(Reply {
            kind: ReplyKind::Notice,
            upload: Some(upload),
            ..
        }) => upload,
        other => bail!("{}", rejection(&other)),
    };
    let mut image = None;
    let mut offset = 0;
    for part in bytes.chunks(PART) {
        let id = RequestId::new();
        let answer = client
            .request(
                &id,
                ClientMessage::PutImagePart(PutImagePart {
                    data: base64::engine::general_purpose::STANDARD
                        .encode(part),
                    id: id.clone(),
                    offset,
                    upload: upload.clone(),
                }),
            )
            .await?;
        match answer {
            ServerMessage::Reply(Reply {
                kind: ReplyKind::Notice,
                image: kept,
                ..
            }) => image = kept.or(image),
            other => bail!("{}", rejection(&other)),
        }
        offset += part.len() as u64;
    }
    client.close().await?;
    image.context("The server kept no image.")
}

/// A file to send, and the name it is sent under.
pub struct Planned {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

/// The files a path holds, to send as one attachment (C33).
pub struct Plan {
    pub files: Vec<Planned>,
    pub bytes: u64,
    /// Links inside a folder and the like, which are left out.
    pub skipped: usize,
}

/// The files at `path`: itself, or what the folder holds, under
/// names that start with its own.
pub fn plan(path: &Path) -> Result<Plan> {
    let last = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .context("A name to send is in UTF-8.")
    };
    let name = last(path)?;
    let real = std::fs::canonicalize(path)
        .with_context(|| format!("Cannot read {}", path.display()))?;
    let mut plan = Plan {
        files: Vec::new(),
        bytes: 0,
        skipped: 0,
    };
    let metadata = std::fs::metadata(&real)?;
    if metadata.is_dir() {
        walk(&real, &name, &mut plan)?;
    } else if metadata.is_file() {
        plan.add(name.clone(), real, metadata.len())?;
    } else {
        bail!("`{name}` is neither a file nor a folder.");
    }
    if plan.files.is_empty() {
        bail!("There is nothing to send in `{name}`.");
    }
    Ok(plan)
}

impl Plan {
    fn add(
        &mut self,
        name: String,
        path: PathBuf,
        size: u64,
    ) -> Result<()> {
        if size > AttachedFile::MOST_FILE {
            bail!("`{name}` is more than 256 MiB.");
        }
        self.bytes += size;
        if self.bytes > AttachedFile::MOST_BYTES {
            bail!("That is more than 1 GiB to send at once.");
        }
        if self.files.len() >= AttachedFile::MOST_FILES {
            bail!("That is more than 10000 files to send at once.");
        }
        self.files.push(Planned { name, path, size });
        Ok(())
    }
}

fn walk(folder: &Path, name: &str, plan: &mut Plan) -> Result<()> {
    let mut entries = std::fs::read_dir(folder)
        .with_context(|| format!("Cannot read {}", folder.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort();
    for entry in entries {
        let Some(last) =
            entry.file_name().and_then(|name| name.to_str())
        else {
            plan.skipped += 1;
            continue;
        };
        let name = format!("{name}/{last}");
        let metadata = std::fs::symlink_metadata(&entry)?;
        if metadata.is_dir() {
            walk(&entry, &name, plan)?;
        } else if metadata.is_file() {
            plan.add(name, entry, metadata.len())?;
        } else {
            plan.skipped += 1;
        }
    }
    Ok(())
}

/// Sends the files of `plan` over a connection of its own, and
/// returns how the server keeps them.
pub async fn upload_files(
    address: &ServerAddress,
    plan: &Plan,
) -> Result<Vec<AttachedFile>> {
    let (mut client, _) = connect(address).await?;
    let mut kept = Vec::new();
    for file in &plan.files {
        let bytes = std::fs::read(&file.path).with_context(|| {
            format!("Cannot read {}", file.path.display())
        })?;
        if bytes.len() as u64 != file.size {
            bail!("`{}` changed while it was sent.", file.name);
        }
        let id = put_file(&mut client, &bytes).await?;
        kept.push(AttachedFile {
            at: None,
            id,
            name: file.name.clone(),
            size: file.size,
        });
    }
    client.close().await?;
    Ok(kept)
}

/// Sends `bytes` as a file, and returns the id it is kept under.
pub async fn put_file(
    client: &mut Client,
    bytes: &[u8],
) -> Result<FileId> {
    let id = RequestId::new();
    let begun = client
        .request(
            &id,
            ClientMessage::PutFile(PutFile {
                id: id.clone(),
                size: bytes.len() as u64,
            }),
        )
        .await?;
    let upload = match begun {
        ServerMessage::Reply(Reply {
            kind: ReplyKind::Notice,
            file: Some(file),
            ..
        }) => return Ok(file),
        ServerMessage::Reply(Reply {
            kind: ReplyKind::Notice,
            upload: Some(upload),
            ..
        }) => upload,
        other => bail!("{}", rejection(&other)),
    };
    let mut kept = None;
    let mut offset = 0;
    for part in bytes.chunks(PART) {
        let id = RequestId::new();
        let answer = client
            .request(
                &id,
                ClientMessage::PutFilePart(PutFilePart {
                    data: base64::engine::general_purpose::STANDARD
                        .encode(part),
                    id: id.clone(),
                    offset,
                    upload: upload.clone(),
                }),
            )
            .await?;
        match answer {
            ServerMessage::Reply(Reply {
                kind: ReplyKind::Notice,
                file,
                ..
            }) => kept = file.or(kept),
            other => bail!("{}", rejection(&other)),
        }
        offset += part.len() as u64;
    }
    kept.context("The server kept no file.")
}

/// The words of a rejection or a fault, or of an answer that is
/// neither.
fn rejection(message: &ServerMessage) -> String {
    message
        .words()
        .unwrap_or("The server answered with something else.")
        .into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    async fn answering(answer: serde_json::Value) -> ServerAddress {
        let listener =
            TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .unwrap();
            socket.next().await.unwrap().unwrap();
            socket
                .send(Message::text(answer.to_string()))
                .await
                .unwrap();
            while let Some(Ok(_)) = socket.next().await {}
        });
        ServerAddress {
            url,
            token: "token".into(),
        }
    }

    #[tokio::test]
    async fn a_greeting_tells_a_state_of_another_build() {
        let state = serde_json::to_value(ServerMessage::State(
            hamlet_testing::realm::state(),
        ))
        .unwrap();
        let read = greet(&answering(state.clone()).await).await;
        assert_eq!(read.unwrap(), Greeting::Read);
        let mut newer = state;
        newer["conversations"] = json!([]);
        let unread = greet(&answering(newer).await).await;
        assert_eq!(unread.unwrap(), Greeting::Unread);
        let fault =
            json!({"type": "fault", "text": "Not this token."});
        let refused = greet(&answering(fault).await).await;
        assert_eq!(
            refused.unwrap_err().to_string(),
            "Not this token."
        );
    }
}
