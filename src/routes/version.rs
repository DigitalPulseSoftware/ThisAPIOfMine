use actix_web::{HttpResponse, Responder};
use actix_web::{get, web};
use cached::CachedGetOrSetAsync;
use serde::Deserialize;

use crate::app_data::AppData;
use crate::config::ApiConfig;
use crate::errors::api::{ErrorCause, RouteError};
use crate::errors::codes::ServerErrorCode;
use crate::game_data::{AssetPerPlatform, GameReleases, GameVersion};

#[derive(Deserialize)]
struct VersionQuery {
    platform: String,
}

#[derive(Clone)]
pub(crate) enum CachedReleased {
    Updater(AssetPerPlatform),
    Game(GameReleases),
}

#[get("/game_version")]
async fn game_version(
    app_data: web::Data<AppData>,
    config: web::Data<ApiConfig>,
    ver_query: web::Query<VersionQuery>,
) -> Result<impl Responder, RouteError> {
    let VersionQuery { platform } = ver_query.0;
    let AppData { cache, fetcher } = app_data.as_ref();
    let mut cache = cache.lock().await;

    // TODO: remove .cloned
    let results_updater_release = cache
        .async_cache_try_get_or_set_with("latest_updater_release", || async {
            fetcher
                .get_latest_updater_release()
                .await
                .map(CachedReleased::Updater)
        })
        .await
        .cloned();

    let updater_releases = match results_updater_release {
        Ok(CachedReleased::Updater(updater_release)) => updater_release,
        Ok(CachedReleased::Game(_)) => unreachable!(),
        Err(err) => return Err(RouteError::ServerError(ErrorCause::Internal, err.into())),
    };

    // TODO: remove .cloned
    let results_game_release = cache
        .async_cache_try_get_or_set_with_mut("latest_game_releases", || async {
            fetcher
                .get_latest_game_releases()
                .await
                .map(CachedReleased::Game)
        })
        .await
        .cloned();

    drop(cache);

    let game_releases = match results_game_release {
        Ok(CachedReleased::Game(game_release)) => game_release,
        Ok(CachedReleased::Updater(_)) => unreachable!(),
        Err(err) => return Err(RouteError::ServerError(ErrorCause::Internal, err.into())),
    };

    // remove the suffix (ex: -server) if any
    let mut updater_platform = platform.clone();
    if updater_platform.contains('-')
        && let Some((platform, arch)) = updater_platform.split_once('_')
    {
        updater_platform = format!(
            "{}_{}",
            platform
                .split_once('-')
                .map_or(platform, |(before, _after)| before),
            arch
        );
    }

    let updater_filename = format!("{}_{}", updater_platform, config.updater_filename);
    let updater_binary = match updater_releases.get(&updater_filename) {
        Some(asset) => asset.clone(),
        None => {
            let msg = format!("No updater binary release found for platform '{updater_platform}'");
            log::error!("{msg}");
            return Err(RouteError::InvalidRequest(
                ServerErrorCode::NotFoundPlatform(updater_platform),
                msg,
            ));
        }
    };

    let game_binary = match game_releases.binaries.get(&platform) {
        Some(asset) => asset.clone(),
        None => {
            let msg = format!("No game binary release found for platform '{platform}'");
            log::error!("{msg}");
            return Err(RouteError::InvalidRequest(
                ServerErrorCode::NotFoundPlatform(platform),
                msg,
            ));
        }
    };

    // Find first Asset matching game version
    let assets = match game_releases.assets {
        Some(assets) => {
            if assets.version < game_binary.version {
                log::error!(
                    "assets don't match game version (game version: {0}, assets version: {1})",
                    game_binary.version,
                    assets.version
                );
                return Err(RouteError::ServerError(
                    ErrorCause::Internal,
                    ServerErrorCode::Internal,
                ));
            }
            assets
        }
        None => {
            let msg = format!(
                "No assets found matching version '{0}'",
                game_binary.version
            );
            log::error!("{msg}");
            return Err(RouteError::InvalidRequest(
                ServerErrorCode::NotFoundPlatform(platform),
                msg,
            ));
        }
    };

    let game_version = game_binary.version.clone();

    Ok(HttpResponse::Ok().json(GameVersion {
        assets: assets.clone(),
        assets_version: assets.version.to_string(),
        binaries: game_binary,
        updater: updater_binary,
        version: game_version.to_string(),
    }))
}
