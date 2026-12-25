use async_trait::async_trait;
use hickory_resolver::proto::rr::RData;
use hickory_resolver::TokioResolver;

use crate::error::BackendError;

/// Injectable DNS TXT resolver used for domain control verification.
#[async_trait]
pub trait TxtResolver: Send + Sync {
    async fn lookup_txt(&self, name: &str) -> Result<Vec<String>, String>;
}

pub struct HickoryTxtResolver {
    resolver: TokioResolver,
}

impl HickoryTxtResolver {
    /// Build a resolver from the host system configuration (with a safe
    /// fallback to the resolver crate's public defaults).
    pub fn from_system() -> Result<Self, BackendError> {
        let resolver = match TokioResolver::builder_tokio() {
            Ok(builder) => builder.build(),
            Err(_) => {
                let config = hickory_resolver::config::ResolverConfig::default();
                let provider = hickory_resolver::net::runtime::TokioRuntimeProvider::default();
                hickory_resolver::Resolver::builder_with_config(config, provider).build()
            }
        }
        .map_err(|e| BackendError::Config(format!("failed to build DNS resolver: {e}")))?;
        Ok(Self { resolver })
    }
}

#[async_trait]
impl TxtResolver for HickoryTxtResolver {
    async fn lookup_txt(&self, name: &str) -> Result<Vec<String>, String> {
        let fqdn = if name.ends_with('.') {
            name.to_owned()
        } else {
            format!("{name}.")
        };
        let lookup = self
            .resolver
            .txt_lookup(fqdn)
            .await
            .map_err(|e| e.to_string())?;
        let mut records = Vec::new();
        for record in lookup.answers() {
            if let RData::TXT(txt) = &record.data {
                let mut joined = String::new();
                for chunk in txt.txt_data.iter() {
                    joined.push_str(&String::from_utf8_lossy(chunk));
                }
                records.push(joined);
            }
        }
        Ok(records)
    }
}
