use anyhow::Context;
use async_trait::async_trait;
use memcache::{CommandError, MemcacheError};

use crate::application::{Cache, CacheError};

pub struct MemcachedCache {
    client: memcache::Client,
}

pub async fn connect(url: &str) -> anyhow::Result<MemcachedCache> {
    MemcachedCache::connect(url).await
}

impl MemcachedCache {
    pub async fn connect(url: &str) -> anyhow::Result<Self> {
        let target = url.to_owned();
        let client = tokio::task::spawn_blocking(move || memcache::Client::connect(target))
            .await
            .context("memcached connection task failed")?
            .context("failed to connect to Memcached")?;
        let ping = client.clone();
        tokio::task::spawn_blocking(move || ping.version())
            .await
            .context("memcached ping task failed")?
            .context("failed to reach Memcached")?;
        Ok(Self { client })
    }
}

fn cache_error(error: MemcacheError) -> CacheError {
    CacheError::new(error.to_string())
}

async fn run<T, F>(task: F) -> Result<T, CacheError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CacheError> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|error| CacheError::new(error.to_string()))?
}

#[async_trait]
impl Cache for MemcachedCache {
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, CacheError> {
        let client = self.client.clone();
        let key = key.to_owned();
        run(move || client.get::<Vec<u8>>(&key).map_err(cache_error)).await
    }

    async fn set(&self, key: &str, value: &[u8], ttl_seconds: u32) -> Result<(), CacheError> {
        let client = self.client.clone();
        let key = key.to_owned();
        let value = value.to_vec();
        run(move || {
            client
                .set(&key, value.as_slice(), ttl_seconds)
                .map_err(cache_error)
        })
        .await
    }

    async fn add(&self, key: &str, value: &[u8], ttl_seconds: u32) -> Result<bool, CacheError> {
        let client = self.client.clone();
        let key = key.to_owned();
        let value = value.to_vec();
        run(
            move || match client.add(&key, value.as_slice(), ttl_seconds) {
                Ok(()) => Ok(true),
                Err(MemcacheError::CommandError(CommandError::KeyExists)) => Ok(false),
                Err(error) => Err(cache_error(error)),
            },
        )
        .await
    }

    async fn delete(&self, key: &str) -> Result<(), CacheError> {
        let client = self.client.clone();
        let key = key.to_owned();
        run(move || client.delete(&key).map(|_| ()).map_err(cache_error)).await
    }

    async fn increment(&self, key: &str, amount: u64) -> Result<Option<u64>, CacheError> {
        let client = self.client.clone();
        let key = key.to_owned();
        run(move || match client.increment(&key, amount) {
            Ok(value) => Ok(Some(value)),
            Err(MemcacheError::CommandError(CommandError::KeyNotFound)) => Ok(None),
            Err(error) => Err(cache_error(error)),
        })
        .await
    }

    async fn ping(&self) -> Result<(), CacheError> {
        let client = self.client.clone();
        run(move || client.version().map(|_| ()).map_err(cache_error)).await
    }
}
