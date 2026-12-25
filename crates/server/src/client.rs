//! Reusable msgtrans session. Use one client for multiple requests.
use crate::protocol::{Command, Reply, LIMIT, REQUEST};
use base64::{engine::general_purpose::STANDARD, Engine};
use msgtrans::{RequestOptions, TcpClientConfig, TransportClient, TransportClientBuilder};
use std::{net::SocketAddr, time::Duration};
pub struct Client(TransportClient);
impl Client {
    pub async fn connect(
        addr: SocketAddr,
        pin: Option<String>,
        server_name: Option<String>,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            addr.ip().is_loopback() || pin.is_some(),
            "remote connections require --pin"
        );
        let mut tcp = TcpClientConfig::new(&addr.to_string())?;
        if let Some(pin) = pin {
            anyhow::ensure!(STANDARD.decode(&pin)?.len() == 32, "invalid pin");
            tcp = tcp
                .spki_pins([pin])
                .server_name(server_name.unwrap_or_else(|| addr.ip().to_string()));
        }
        let mut client = TransportClientBuilder::new().protocol(tcp).build().await?;
        tokio::time::timeout(Duration::from_secs(5), client.connect()).await??;

        Ok(Self(client))
    }
    pub async fn request(&self, input: Command) -> anyhow::Result<Reply> {
        let data = serde_json::to_vec(&input)?;
        if data.len() > LIMIT {
            return Ok(Reply::too_large("request"));
        }
        let reply = self
            .0
            .request_with_options(
                data.into(),
                RequestOptions::default()
                    .biz_type(REQUEST)
                    .timeout(Duration::from_secs(6)),
            )
            .await?;
        if reply.len() > LIMIT {
            return Ok(Reply::too_large("response"));
        }
        Ok(serde_json::from_slice(&reply)?)
    }
    pub async fn disconnect(self) -> anyhow::Result<()> {
        self.0.disconnect().await?;
        Ok(())
    }
}
