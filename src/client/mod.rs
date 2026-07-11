//! Blockchain client for interacting with Subspace/Substrate nodes

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{net::IpAddr, sync::Arc, time::Duration};
use subxt::{
    backend::{
        legacy::LegacyRpcMethods,
        rpc::{RpcClient, RpcParams},
    },
    config::substrate::SubstrateConfig,
    OnlineClient,
};
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChainInfo {
    pub chain: String,
    pub node_name: String,
    pub node_version: String,
    pub latest_finalized_block: u64,
    pub genesis_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PalletInfo {
    pub index: u8,
    pub name: String,
}

/// Client for interacting with a Subspace/Substrate node
pub struct SubspaceClient {
    client: Arc<OnlineClient<SubstrateConfig>>,
    rpc: RpcClient,
    timeout: Duration,
}

impl SubspaceClient {
    /// Create a new client connected to the specified URL
    pub async fn new(url: &str) -> Result<Self> {
        Self::connect(url, Duration::from_secs(10), false).await
    }

    pub async fn connect(
        url: &str,
        timeout: Duration,
        allow_insecure_remote: bool,
    ) -> Result<Self> {
        validate_endpoint(url, allow_insecure_remote)?;
        let rpc = tokio::time::timeout(timeout, RpcClient::from_insecure_url(url))
            .await
            .context("connection timed out")??;
        let client = tokio::time::timeout(timeout, OnlineClient::from_rpc_client(rpc.clone()))
            .await
            .context("metadata request timed out")??;
        Ok(Self {
            client: Arc::new(client),
            rpc,
            timeout,
        })
    }

    /// Get a reference to the underlying client
    pub fn client(&self) -> &OnlineClient<SubstrateConfig> {
        &self.client
    }

    /// Get the chain name
    pub async fn chain_name(&self) -> Result<String> {
        Ok(self.legacy().system_chain().await?)
    }

    /// Get the latest finalized block number
    pub async fn latest_block_number(&self) -> Result<u64> {
        let header = self.legacy().chain_get_finalized_head().await?;
        let header = self
            .legacy()
            .chain_get_header(Some(header))
            .await?
            .context("finalized header was not available")?;
        Ok(header.number.into())
    }

    pub async fn chain_info(&self) -> Result<ChainInfo> {
        let legacy = self.legacy();
        let chain = legacy.system_chain().await?;
        let node_name = legacy.system_name().await?;
        let node_version = legacy.system_version().await?;
        let latest_finalized_block = self.latest_block_number().await?;
        let genesis_hash = legacy.genesis_hash().await?;
        Ok(ChainInfo {
            chain,
            node_name,
            node_version,
            latest_finalized_block,
            genesis_hash: format!("{genesis_hash:#x}"),
        })
    }

    pub fn pallets(&self) -> Vec<PalletInfo> {
        self.client
            .metadata()
            .pallets()
            .map(|pallet| PalletInfo {
                index: pallet.index(),
                name: pallet.name().to_owned(),
            })
            .collect()
    }

    pub async fn rpc_methods(&self) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Methods {
            methods: Vec<String>,
        }
        let value: Methods = self.request("rpc_methods", &[]).await?;
        Ok(value.methods)
    }

    pub async fn raw_request(
        &self,
        method: &str,
        params: &[Value],
        allow_unsafe: bool,
    ) -> Result<Value> {
        if !allow_unsafe && !is_read_only_method(method) {
            bail!("RPC method '{method}' is not in the read-only allowlist; pass --allow-unsafe to call it")
        }
        self.request(method, params).await
    }

    async fn request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: &[Value],
    ) -> Result<T> {
        let mut rpc_params = RpcParams::new();
        for param in params {
            rpc_params.push(param)?;
        }
        Ok(
            tokio::time::timeout(self.timeout, self.rpc.request(method, rpc_params))
                .await
                .with_context(|| format!("RPC method '{method}' timed out"))??,
        )
    }

    fn legacy(&self) -> LegacyRpcMethods<SubstrateConfig> {
        LegacyRpcMethods::new(self.rpc.clone())
    }
}

pub fn validate_endpoint(endpoint: &str, allow_insecure_remote: bool) -> Result<()> {
    let url = Url::parse(endpoint).context("invalid node URL")?;
    if !matches!(url.scheme(), "ws" | "wss") {
        bail!("node URL must use ws:// or wss://")
    }
    let host = url.host_str().context("node URL must include a host")?;
    let local = host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if url.scheme() == "ws" && !local && !allow_insecure_remote {
        bail!("unencrypted ws:// is only allowed for loopback endpoints; use wss:// or --allow-insecure-remote")
    }
    Ok(())
}

pub fn is_read_only_method(method: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "chain_", "state_", "system_", "rpc_", "payment_", "mmr_", "beefy_",
    ];
    PREFIXES.iter().any(|prefix| method.starts_with(prefix)) && !method.starts_with("state_call")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    // This is a test that requires a running node
    #[tokio::test]
    #[serial]
    #[ignore = "requires a running node"]
    async fn test_client_connection() -> Result<()> {
        let _client = SubspaceClient::new("ws://localhost:9944").await?;
        Ok(())
    }

    #[test]
    fn endpoints_require_encryption_off_host() {
        assert!(validate_endpoint("ws://localhost:9944", false).is_ok());
        assert!(validate_endpoint("wss://rpc.example.com", false).is_ok());
        assert!(validate_endpoint("ws://rpc.example.com", false).is_err());
        assert!(validate_endpoint("http://localhost:9933", true).is_err());
    }

    #[test]
    fn unsafe_rpc_is_not_read_only() {
        assert!(is_read_only_method("chain_getHeader"));
        assert!(!is_read_only_method("author_submitExtrinsic"));
        assert!(!is_read_only_method("state_call"));
    }
}
