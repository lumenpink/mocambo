//! Token de serviço somente leitura (ticket #49).
//!
//! Molde: service tokens do Lauda. O token em claro só existe na criação;
//! no servidor fica apenas o hash SHA-256. A identidade do token é uma
//! usuária comum para fins de escopo (`users/<user_id>/...` + ACLs de
//! pastas compartilhadas), com a restrição adicional do escopo `read`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;

pub const SERVICE_TOKEN_PREFIX: &str = "moca_svc_";
pub const DEFAULT_EXPIRY_DAYS: u64 = 365;

/// Escopo de um token de serviço. `read` só lê; `rw` lê e escreve dentro
/// do escopo da identidade (espaço próprio + ACLs), nunca fora dele.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceTokenScope {
    Read,
    Rw,
}

impl ServiceTokenScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            ServiceTokenScope::Read => "read",
            ServiceTokenScope::Rw => "rw",
        }
    }

    pub fn from_db(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "read" => Some(ServiceTokenScope::Read),
            "rw" => Some(ServiceTokenScope::Rw),
            _ => None,
        }
    }

    pub fn can_write(&self) -> bool {
        matches!(self, ServiceTokenScope::Rw)
    }
}

impl std::str::FromStr for ServiceTokenScope {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::from_db(raw).ok_or_else(|| format!("escopo de token inválido: {raw}"))
    }
}

/// Token recém-criado. `token` é o valor em claro, exibido uma única vez.
#[derive(Debug, Clone)]
pub struct CreatedServiceToken {
    pub id: String,
    pub token: String,
    pub expires_at: i64,
}

/// Metadados de um token existente, sem token e sem hash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceTokenInfo {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub scope: ServiceTokenScope,
    pub groups: Vec<String>,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked: bool,
}

/// Identidade resolvida a partir de um token válido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedServiceToken {
    pub id: String,
    pub user_id: String,
    pub scope: ServiceTokenScope,
    pub groups: Vec<String>,
}

/// Registro de auditoria de um acesso autenticado por token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceTokenAuditEntry {
    pub id: i64,
    pub token_id: String,
    pub route: String,
    pub target: Option<String>,
    pub created_at: i64,
}

/// Hash SHA-256 hexadecimal do token bruto, para armazenamento seguro.
pub fn hash_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

fn random_hex(bytes: usize) -> std::io::Result<String> {
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(hex::encode(buf))
}

/// Gera um token novo: prefixo + 32 bytes de entropia do sistema.
pub fn generate_token() -> std::io::Result<String> {
    Ok(format!("{SERVICE_TOKEN_PREFIX}{}", random_hex(32)?))
}

/// Gera um identificador curto e opaco para o token.
pub fn generate_token_id() -> std::io::Result<String> {
    random_hex(8)
}

/// O cabeçalho apresenta um token de serviço? Só o formato; a validade
/// é decidida pela verificação do hash no banco.
pub fn bearer_service_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?
        .trim();
    if raw.starts_with(SERVICE_TOKEN_PREFIX) && raw.len() > SERVICE_TOKEN_PREFIX.len() {
        Some(raw.to_string())
    } else {
        None
    }
}
