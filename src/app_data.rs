use cached::TtlCache;
use tokio::sync::Mutex;

use crate::fetcher::Fetcher;
use crate::routes::version::CachedReleased;

pub struct AppData {
    pub cache: Mutex<TtlCache<&'static str, CachedReleased>>,
    pub fetcher: Fetcher,
}
