use std::sync::Arc;

use crate::auth::oidc::OidcClient;
use crate::config::Config;
use crate::db::MetadataRepository;
use crate::security::rate_limit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Arc<dyn MetadataRepository>,
    pub oidc: Option<Arc<OidcClient>>,
    pub rate_limiter: RateLimiter,
}
