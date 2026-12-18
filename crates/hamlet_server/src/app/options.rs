//! What the server is started with, read from its command line.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use bevy_ecs::resource::Resource;

const USAGE: &str = "usage: hamlet_server [--home <dir>] [--port \
                     <n>] [--listen <address:port>] [--advertise \
                     <address:port>]... [--faux <file>]";

/// The options the server is started with.
#[derive(Resource)]
pub struct Options {
    pub home: PathBuf,
    /// The port of the plain WebSocket on the loopback address.
    pub port: u16,
    /// Where clients on the network reach the server, over TLS alone
    /// (S36); none keeps the server to this machine.
    pub listen: Option<SocketAddr>,
    /// The addresses an invitation names for the listener, when it
    /// is bound to every address or a client reaches it by another
    /// name.
    pub advertise: Vec<String>,
    pub faux: Option<PathBuf>,
}

impl Options {
    pub fn parse(
        mut args: impl Iterator<Item = OsString>,
    ) -> Result<Self> {
        let mut home = std::env::var_os("HAMLET_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let mut port = 7313;
        let mut listen = std::env::var("HAMLET_LISTEN")
            .ok()
            .filter(|text| !text.is_empty())
            .map(|text| parse_listen(&text))
            .transpose()?;
        let mut advertise = std::env::var("HAMLET_ADVERTISE")
            .ok()
            .map(|text| {
                text.split(',')
                    .map(str::trim)
                    .filter(|each| !each.is_empty())
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut faux = None;
        while let Some(flag) = args.next() {
            let mut value = || args.next().context(USAGE);
            match flag.to_str() {
                Some("--home") => home = Some(value()?.into()),
                Some("--port") => {
                    port = value()?
                        .to_str()
                        .context("port must be a number")?
                        .parse()
                        .context("port must be 0 to 65535")?;
                }
                Some("--listen") => {
                    listen = Some(parse_listen(
                        value()?
                            .to_str()
                            .context("listen must be an address")?,
                    )?);
                }
                Some("--advertise") => advertise.push(
                    value()?
                        .to_str()
                        .context("advertise must be an address")?
                        .to_owned(),
                ),
                Some("--faux") => faux = Some(value()?.into()),
                _ => bail!(USAGE),
            }
        }
        let home = home
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|p| PathBuf::from(p).join(".hamlet"))
            })
            .context("set --home or HAMLET_HOME")?;
        Ok(Self {
            home,
            port,
            listen,
            advertise,
            faux,
        })
    }
}

/// The address `text` names, as `--listen` or `HAMLET_LISTEN` gave
/// it.
fn parse_listen(text: &str) -> Result<SocketAddr> {
    text.parse().with_context(|| {
        format!(
            "listen must be an address and port, as 0.0.0.0:7314, \
             not {text}"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn a_server_listens_on_this_machine_alone_unless_told_where() {
        let options = parse(&["--home", "/realm"]).unwrap();
        assert_eq!(options.listen, None);
        assert!(options.advertise.is_empty());
    }

    #[test]
    fn listen_and_advertise_name_the_network_address() {
        let options = parse(&[
            "--home",
            "/realm",
            "--listen",
            "0.0.0.0:7314",
            "--advertise",
            "mac.local:7314",
            "--advertise",
            "192.168.1.20:7314",
        ])
        .unwrap();
        assert_eq!(
            options.listen,
            Some("0.0.0.0:7314".parse().unwrap())
        );
        assert_eq!(
            options.advertise,
            ["mac.local:7314", "192.168.1.20:7314"]
        );
    }

    #[test]
    fn a_listen_address_without_a_port_is_refused() {
        assert!(
            parse(&["--home", "/realm", "--listen", "0.0.0.0"])
                .is_err()
        );
    }
}
