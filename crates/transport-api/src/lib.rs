#![forbid(unsafe_code)]
use async_trait::async_trait;
use crypto::{Error, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
/// Physical routing hint, never a proof of identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeerInfo(pub [u8; 6]);
/// Bounded byte transport with no cryptographic responsibilities.
#[async_trait]
pub trait Link: Send {
    /// Write a complete record.
    async fn write(&mut self, bytes: &[u8]) -> Result<()>;
    /// Fill the supplied record buffer or fail the connection.
    async fn read(&mut self, bytes: &mut [u8]) -> Result<()>;
}
/// Candidate link pending authentication.
pub struct Connection {
    /// Observed remote address.
    pub peer: PeerInfo,
    /// Ordered byte channel.
    pub link: Box<dyn Link>,
}
/// Pluggable connection factory.
#[async_trait]
pub trait Transport: Send + Sync {
    /// Make an outbound connection to a configured peer.
    async fn connect(&self, peer: &PeerInfo) -> Result<Connection>;
    /// Accept a candidate from the address allowlist.
    async fn accept(&self) -> Result<Connection>;
}
#[async_trait]
impl Link for DuplexStream {
    async fn write(&mut self, b: &[u8]) -> Result<()> {
        Ok(self.write_all(b).await?)
    }
    async fn read(&mut self, b: &mut [u8]) -> Result<()> {
        self.read_exact(b).await?;
        Ok(())
    }
}
/// Paired in-memory transport for offline integration tests.
pub struct Mock {
    local: PeerInfo,
    remote: PeerInfo,
    tx: tokio::sync::mpsc::Sender<Connection>,
    rx: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<Connection>>,
}
impl Mock {
    /// Connect a pair with independent bounded accept queues.
    pub fn pair(a: PeerInfo, b: PeerInfo) -> (Self, Self) {
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        let (ty, ry) = tokio::sync::mpsc::channel(2);
        (
            Self {
                local: a,
                remote: b,
                tx,
                rx: ry.into(),
            },
            Self {
                local: b,
                remote: a,
                tx: ty,
                rx: rx.into(),
            },
        )
    }
}
#[async_trait]
impl Transport for Mock {
    async fn connect(&self, p: &PeerInfo) -> Result<Connection> {
        if *p != self.remote {
            return Err(Error::Invalid);
        }
        let (a, b) = tokio::io::duplex(65536);
        self.tx
            .send(Connection {
                peer: self.local,
                link: Box::new(a),
            })
            .await
            .map_err(|_| Error::Limit)?;
        Ok(Connection {
            peer: *p,
            link: Box::new(b),
        })
    }
    async fn accept(&self) -> Result<Connection> {
        self.rx.lock().await.recv().await.ok_or(Error::Limit)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn allowlist() {
        let (m, _) = Mock::pair(PeerInfo([1; 6]), PeerInfo([2; 6]));
        assert!(m.connect(&PeerInfo([3; 6])).await.is_err());
    }
}
