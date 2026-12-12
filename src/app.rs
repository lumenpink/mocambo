use crate::api::{router as api_router, AppState};
use crate::auth::{
    audit_service_token, ensure_write_allowed, extract_identity, peer_ip_from_extensions,
};
use crate::config::Config;
use crate::db::Database;
use crate::pipelines::start_pipeline_worker;
use crate::webdav::UserScopedFs;
use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Router;
use dav_server::memls::MemLs;
use dav_server::DavHandler;
use std::sync::Arc;
use tokio::sync::Notify;

pub async fn create_app(
    config: Config,
    db: Database,
) -> Result<Router, Box<dyn std::error::Error>> {
    let fuxico = Arc::new(crate::fuxico::FuxicoClient::new(
        config.fuxico_base_url.clone(),
        config.fuxico_api_token.clone(),
        config.fuxico_validation_token_resolved().to_string(),
    ));

    let (indexer_tx, indexer_rx) = tokio::sync::mpsc::channel(512);
    let indexer_handle = crate::indexer::IndexerHandle::new(indexer_tx);
    let vision = crate::vision::create_default_embedder();
    crate::indexer::start_indexer(
        indexer_rx,
        db.clone(),
        config.storage_dir.clone(),
        vision.clone(),
    );

    let pipeline_notify = Arc::new(Notify::new());
    let pipelines_arc = Arc::new(config.pipelines.clone());
    start_pipeline_worker(
        config.clone(),
        db.clone(),
        indexer_handle.clone(),
        pipeline_notify.clone(),
    );

    let lock_system = (*MemLs::new()).clone();

    let state = AppState {
        db: db.clone(),
        config: config.clone(),
        fuxico: fuxico.clone(),
        vision,
    };

    let app = api_router(state).fallback(move |req: Request| {
        let config = config.clone();
        let db = db.clone();
        let fuxico = fuxico.clone();
        let indexer_handle = indexer_handle.clone();
        let pipelines_arc = pipelines_arc.clone();
        let pipeline_notify = pipeline_notify.clone();
        let lock_system = lock_system.clone();
        async move {
            let peer_ip = peer_ip_from_extensions(req.extensions());
            let identity = match extract_identity(&config, &db, peer_ip, req.headers()) {
                Ok(id) => id,
                Err(err) => return err.into_http_response(),
            };
            // WebDAV fica fora do escopo read (#49); token rw lê e escreve
            // dentro do escopo da identidade, com ACL aplicada na camada
            // WebDAV (#51).
            if let Err(resp) = ensure_write_allowed(&identity) {
                return *resp;
            }
            audit_service_token(
                &db,
                &identity,
                &format!("WebDAV {}", req.method()),
                Some(req.uri().path()),
            );

            let rel_dav = dav_rel_path(req.uri().path());
            if matches!(req.method().as_str(), "DELETE" | "MOVE")
                && (is_protected_virtual_dav_root(rel_dav)
                    || pipelines_arc.is_protected_dav_path(rel_dav))
            {
                return (
                    StatusCode::FORBIDDEN,
                    "Operação proibida em pasta protegida",
                )
                    .into_response();
            }

            let user_root = match config.ensure_user_dirs(&identity.user_id) {
                Ok(p) => p,
                Err(_) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Erro ao preparar diretório da usuária",
                    )
                        .into_response();
                }
            };
            if pipelines_arc.ensure_user_pipeline_dirs(&user_root).is_err() {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Erro ao preparar pastas de pipeline",
                )
                    .into_response();
            }

            let source = req
                .headers()
                .get("x-mocambo-source")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let original_path = req
                .headers()
                .get("x-mocambo-original-path")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());

            let fs = UserScopedFs::new(
                config.storage_dir.clone(),
                user_root,
                db,
                identity.user_id.clone(),
                identity.groups,
                Some(fuxico),
                Some(indexer_handle),
                pipelines_arc,
                pipeline_notify,
                source,
                original_path,
            );

            let dav_handler = DavHandler::builder()
                .strip_prefix("/dav")
                .filesystem(fs)
                .locksystem(Box::new(lock_system))
                .principal(&identity.user_id)
                .build_handler();

            let res = dav_handler.handle(req).await;
            res.map(Body::new).into_response()
        }
    });

    Ok(app)
}

fn dav_rel_path(uri_path: &str) -> &str {
    uri_path
        .trim_start_matches('/')
        .strip_prefix("dav")
        .unwrap_or(uri_path.trim_start_matches('/'))
        .trim_matches('/')
}

fn is_protected_virtual_dav_root(rel_dav: &str) -> bool {
    let mut parts = rel_dav.split('/').filter(|s| !s.is_empty());
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(crate::webdav::SHARED_MOUNT_NAME), None, None)
            | (Some(crate::webdav::SHARED_MOUNT_NAME), Some(_), None)
    )
}
