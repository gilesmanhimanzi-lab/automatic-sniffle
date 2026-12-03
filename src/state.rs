use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub jwt_secret: Arc<String>,
}

impl AppState {
    /// Creates a new application state.
    pub fn new(db: PgPool, jwt_secret: String) -> Self {
        Self {
            db,
            jwt_secret: Arc::new(jwt_secret),
        }
    }
}