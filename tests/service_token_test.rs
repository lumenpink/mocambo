use axum::body::Body;
use axum::http::{Request, StatusCode};
use mocambo::app::create_app;
use mocambo::config::Config;
use mocambo::db::{Database, SharePermission};
use mocambo::service_tokens::{ServiceTokenScope, SERVICE_TOKEN_PREFIX};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

fn sha256_hex(content: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content);
    hex::encode(hasher.finalize())
}

struct Fixture {
    _temp: TempDir,
    _config: Config,
    db: Database,
    app: axum::Router,
    token: String,
    token_id: String,
    blau_hash: String,
    lumen_hash: String,
}

async fn seed_file(
    config: &Config,
    db: &Database,
    user_id: &str,
    storage_path: &str,
    physical: std::path::PathBuf,
    content: &str,
) -> String {
    if let Some(parent) = physical.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&physical, content).unwrap();
    let hash = sha256_hex(content.as_bytes());
    let file_name = storage_path.rsplit('/').next().unwrap();
    db.record_file(
        user_id,
        storage_path,
        file_name,
        content.len() as i64,
        &hash,
        "text/plain",
    )
    .unwrap();
    let record = db
        .get_file_by_storage_path(storage_path)
        .unwrap()
        .expect("arquivo semeado deve existir");
    db.index_file_content(record.id, storage_path, file_name, content)
        .unwrap();
    let _ = config;
    hash
}

async fn fixture() -> Fixture {
    let temp = TempDir::new().unwrap();
    let config = Config::new_for_test(temp.path());
    let db = Database::init(&config.db_path).unwrap();

    let created = db
        .create_service_token("blau", "blau-leitura", ServiceTokenScope::Read, &[], None)
        .unwrap();

    let blau_content = "documento azul da blau sobre o mocambo";
    let blau_hash = seed_file(
        &config,
        &db,
        "blau",
        "users/blau/notas/azul.txt",
        config.user_dir("blau").join("notas/azul.txt"),
        blau_content,
    )
    .await;

    let lumen_content = "documento azul secreto da lumen";
    let lumen_hash = seed_file(
        &config,
        &db,
        "lumen",
        "users/lumen/notas/azul.txt",
        config.user_dir("lumen").join("notas/azul.txt"),
        lumen_content,
    )
    .await;

    db.create_shared_folder("cofre", "Cofre", "lumen").unwrap();
    db.grant_shared_folder_access("cofre", "user", "blau", SharePermission::Ro)
        .unwrap();
    seed_file(
        &config,
        &db,
        "lumen",
        "shared/cofre/azul.txt",
        config.shared_dir("cofre").join("azul.txt"),
        "documento azul compartilhado no cofre",
    )
    .await;

    let app = create_app(config.clone(), db.clone()).await.unwrap();

    Fixture {
        _temp: temp,
        _config: config,
        db,
        app,
        token: created.token,
        token_id: created.id,
        blau_hash,
        lumen_hash,
    }
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

#[tokio::test]
async fn test_create_and_verify_service_token() {
    let temp = TempDir::new().unwrap();
    let config = Config::new_for_test(temp.path());
    let db = Database::init(&config.db_path).unwrap();

    let created = db
        .create_service_token(
            "blau",
            "blau-leitura",
            ServiceTokenScope::Read,
            &["leitoras".to_string()],
            None,
        )
        .unwrap();

    assert!(
        created.token.starts_with(SERVICE_TOKEN_PREFIX),
        "token deve ter prefixo {SERVICE_TOKEN_PREFIX}: {}",
        created.token
    );
    assert!(created.token.len() > SERVICE_TOKEN_PREFIX.len() + 32);

    let verified = db
        .verify_service_token(&created.token)
        .expect("token recém-criado deve verificar");
    assert_eq!(verified.id, created.id);
    assert_eq!(verified.user_id, "blau");
    assert_eq!(verified.scope, ServiceTokenScope::Read);
    assert_eq!(verified.groups, vec!["leitoras".to_string()]);

    assert!(db.verify_service_token("moca_svc_inexistente").is_none());
    assert!(db.verify_service_token("outro-formato").is_none());

    let listed = db.list_service_tokens("blau").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, created.id);
    assert_eq!(listed[0].name, "blau-leitura");
    assert!(!listed[0].revoked);
}

#[tokio::test]
async fn test_expired_and_revoked_token_do_not_verify() {
    let temp = TempDir::new().unwrap();
    let config = Config::new_for_test(temp.path());
    let db = Database::init(&config.db_path).unwrap();

    let expired = db
        .create_service_token("blau", "expirado", ServiceTokenScope::Read, &[], Some(0))
        .unwrap();
    assert!(
        db.verify_service_token(&expired.token).is_none(),
        "token expirado não pode verificar"
    );

    let created = db
        .create_service_token("blau", "revogavel", ServiceTokenScope::Read, &[], None)
        .unwrap();
    assert!(db.verify_service_token(&created.token).is_some());

    let revoked = db.revoke_service_token("blau", &created.id).unwrap();
    assert!(revoked);
    assert!(
        db.verify_service_token(&created.token).is_none(),
        "token revogado não pode verificar"
    );

    let listed = db.list_service_tokens("blau").unwrap();
    let info = listed.iter().find(|t| t.id == created.id).unwrap();
    assert!(info.revoked);
}

#[tokio::test]
async fn test_search_with_service_token_respects_scope() {
    let fx = fixture().await;

    let req = Request::builder()
        .method("GET")
        .uri("/api/search?q=azul")
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let data = body_json(res).await;
    assert_eq!(
        data["total"], 2,
        "busca da blau deve achar o arquivo dela e o compartilhado, não o da lumen: {data}"
    );
    let paths: Vec<&str> = data["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["storage_path"].as_str())
        .collect();
    assert!(paths.contains(&"users/blau/notas/azul.txt"));
    assert!(paths.contains(&"shared/cofre/azul.txt"));
    assert!(!paths.contains(&"users/lumen/notas/azul.txt"));
}

#[tokio::test]
async fn test_raw_and_check_with_service_token() {
    let fx = fixture().await;

    // Raw do próprio arquivo: 200
    let req = Request::builder()
        .method("GET")
        .uri("/raw/notas/azul.txt")
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Check do próprio hash: 200
    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/files/check/{}", fx.blau_hash))
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Check do hash da lumen, fora do escopo: 404, sem vazar existência
    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/files/check/{}", fx.lumen_hash))
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_invalid_service_token_is_401_without_fallback() {
    let fx = fixture().await;

    for uri in ["/api/search?q=azul", "/raw/notas/azul.txt", "/api/files"] {
        let req = Request::builder()
            .method("GET")
            .uri(uri)
            .header("Authorization", "Bearer moca_svc_tokeninvalido")
            .body(Body::empty())
            .unwrap();
        let res = fx.app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            res.status(),
            StatusCode::UNAUTHORIZED,
            "token inválido em {uri} deve ser 401, sem fallback anônimo"
        );
    }
}

#[tokio::test]
async fn test_write_routes_reject_service_token_with_403() {
    let fx = fixture().await;
    let auth = format!("Bearer {}", fx.token);

    // Dedup (escrita)
    let payload = json!({
        "sha256": fx.blau_hash,
        "storage_path": "/dav/Drive/copia.txt",
        "file_name": "copia.txt"
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/files/dedup")
        .header("content-type", "application/json")
        .header("Authorization", &auth)
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN, "dedup com token read");

    // Criar share (escrita)
    let payload = json!({ "storage_path": "users/blau/notas/azul.txt" });
    let req = Request::builder()
        .method("POST")
        .uri("/api/shares")
        .header("content-type", "application/json")
        .header("Authorization", &auth)
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN, "share com token read");

    // Criar pasta compartilhada (escrita)
    let payload = json!({ "slug": "nova", "display_name": "Nova" });
    let req = Request::builder()
        .method("POST")
        .uri("/api/shared-folders")
        .header("content-type", "application/json")
        .header("Authorization", &auth)
        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        res.status(),
        StatusCode::FORBIDDEN,
        "shared-folder com token read"
    );

    // WebDAV PUT (escrita, fora do escopo read)
    let req = Request::builder()
        .method("PUT")
        .uri("/dav/notas/novo.txt")
        .header("Authorization", &auth)
        .body(Body::from("tentativa de escrita"))
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN, "WebDAV com token read");

    // S3 PUT (escrita, fora do escopo read)
    let req = Request::builder()
        .method("PUT")
        .uri("/s3/bucket/chave.txt")
        .header("Authorization", &auth)
        .body(Body::from("tentativa de escrita"))
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN, "S3 com token read");
}

#[tokio::test]
async fn test_service_token_access_is_audited() {
    let fx = fixture().await;

    let req = Request::builder()
        .method("GET")
        .uri("/api/search?q=azul")
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let req = Request::builder()
        .method("GET")
        .uri("/raw/notas/azul.txt")
        .header("Authorization", format!("Bearer {}", fx.token))
        .body(Body::empty())
        .unwrap();
    let res = fx.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let audit = fx.db.list_service_token_audit(&fx.token_id).unwrap();
    assert!(
        audit.len() >= 2,
        "acessos com token devem ser auditados: {audit:?}"
    );
    assert!(audit.iter().any(|e| e.route.contains("search")));
    assert!(audit.iter().any(|e| e.route.contains("raw")));
    for entry in &audit {
        assert!(
            !entry.route.contains(&fx.token)
                && !entry.target.as_deref().unwrap_or("").contains(&fx.token),
            "auditoria nunca pode conter o token"
        );
    }
}

#[tokio::test]
async fn test_no_token_behavior_unchanged_with_require_auth() {
    // Rotas que antes não extraíam identidade (check, sources, S3, revoke
    // de share) mantêm o comportamento sem token mesmo com require_auth:
    // a guarda do token de serviço só age quando o token é apresentado.
    let temp = TempDir::new().unwrap();
    let mut config = Config::new_for_test(temp.path());
    config.require_auth = true;
    let db = Database::init(&config.db_path).unwrap();

    let content = "documento azul sem token";
    let hash = seed_file(
        &config,
        &db,
        "lumen",
        "users/lumen/notas/azul.txt",
        config.user_dir("lumen").join("notas/azul.txt"),
        content,
    )
    .await;

    let app = create_app(config.clone(), db.clone()).await.unwrap();

    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/files/check/{hash}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "check sem token");

    let req = Request::builder()
        .method("GET")
        .uri("/api/files/sources")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "sources sem token");

    let req = Request::builder()
        .method("PUT")
        .uri("/s3/bucket/chave.txt")
        .body(Body::from("conteudo s3"))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "S3 PUT sem token");

    let req = Request::builder()
        .method("DELETE")
        .uri("/api/shares/token-inexistente")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        res.status(),
        StatusCode::NOT_FOUND,
        "revoke share sem token"
    );

    // Com token inválido apresentado, continua fail-closed.
    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/files/check/{hash}"))
        .header("Authorization", "Bearer moca_svc_tokeninvalido")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(
        res.status(),
        StatusCode::UNAUTHORIZED,
        "check com token inválido"
    );
}
