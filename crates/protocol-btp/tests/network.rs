#![forbid(unsafe_code)]
use crypto::Result;
use identity::Identity;
use protocol_btp::{BtpSession, RECORD, Session};
use transport_api::{Link, Mock, PeerInfo, Transport};
struct Faults(Box<dyn Link>, usize, Vec<u8>);
#[async_trait::async_trait]
impl Link for Faults {
    async fn read(&mut self, b: &mut [u8]) -> Result<()> {
        self.0.read(b).await
    }
    async fn write(&mut self, b: &[u8]) -> Result<()> {
        if b.len() != RECORD {
            return self.0.write(b).await;
        }
        self.1 += 1;
        match self.1 {
            1 => Ok(()),
            2 => {
                self.2 = b.to_vec();
                Ok(())
            }
            _ => {
                self.0.write(b).await?;
                self.0.write(&self.2).await?;
                self.0.write(&self.2).await
            }
        }
    }
}
#[tokio::test]
async fn loss_reordering_and_replay() -> Result<()> {
    let a = Identity::restore([1; 32].into(), "A".into(), [1; 6])?;
    let b = Identity::restore([2; 32].into(), "B".into(), [2; 6])?;
    let (x, y) = Mock::pair(PeerInfo([1; 6]), PeerInfo([2; 6]));
    let mut c = x.connect(&PeerInfo([2; 6])).await?;
    c.link = Box::new(Faults(c.link, 0, vec![]));
    let d = y.accept().await?;
    let (mut s, mut r) = tokio::try_join!(
        Session::establish(c, &a, b.card(), true),
        Session::establish(d, &b, a.card(), false)
    )?;
    for i in 0..3 {
        s.send_stream(&[i]).await?
    }
    assert_eq!(r.recv_stream().await?, [2]);
    assert_eq!(r.recv_stream().await?, [1]);
    assert!(r.recv_stream().await.is_err());
    Ok(())
}
#[tokio::test]
async fn address_alone_cannot_authenticate() -> Result<()> {
    let a = Identity::restore([1; 32].into(), "A".into(), [1; 6])?;
    let b = Identity::restore([2; 32].into(), "B".into(), [2; 6])?;
    let other = Identity::restore([3; 32].into(), "B".into(), [2; 6])?;
    let target = PeerInfo([2; 6]);
    let (x, y) = Mock::pair(PeerInfo([1; 6]), target);
    let c = x.connect(&target).await?;
    let d = y.accept().await?;
    let (dial, listen) = tokio::join!(
        Session::establish(c, &a, b.card(), true),
        Session::establish(d, &other, a.card(), false)
    );
    assert!(listen.is_err() && dial.is_err());
    Ok(())
}
