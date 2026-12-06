use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::config::Config;

/// Identidade extraída dos cabeçalhos confiáveis de autenticação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestIdentity {
    pub user_id: String,
    pub groups: Vec<String>,
}

/// Erros de autenticação/autorização de proxy e usuária.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    UntrustedProxy,
    InvalidUsername,
    Unauthenticated,
}

impl AuthError {
    pub fn into_http_response(self) -> Response {
        match self {
            AuthError::UntrustedProxy => (
                StatusCode::FORBIDDEN,
                "Cabeçalho de proxy de origem não confiável",
            )
                .into_response(),
            AuthError::InvalidUsername => {
                (StatusCode::BAD_REQUEST, "Identificador de usuária inválido").into_response()
            }
            AuthError::Unauthenticated => {
                (StatusCode::UNAUTHORIZED, "Autenticação necessária").into_response()
            }
        }
    }
}

/// Extractor opcional do IP de origem compatível com `ConnectInfo<SocketAddr>` e testes `oneshot`.
#[derive(Debug, Clone, Copy)]
pub struct PeerIp(pub IpAddr);

impl<S> FromRequestParts<S> for PeerIp
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        Ok(PeerIp(ip))
    }
}

/// Extrai o IP de origem a partir das extensões da requisição (fallback `127.0.0.1` em testes).
pub fn peer_ip_from_extensions(extensions: &axum::http::Extensions) -> IpAddr {
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// Verifica se o nome de usuária é seguro para compor caminhos em `users/<user_id>/`.
pub fn is_valid_username(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 64 || raw == "." || raw == ".." {
        return false;
    }
    if raw.eq_ignore_ascii_case("users") || raw.eq_ignore_ascii_case("shared") {
        return false;
    }
    raw.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Verifica se um endereço IP pertence a algum bloco CIDR configurado.
pub fn is_ip_in_cidrs(ip: IpAddr, cidrs: &[String]) -> bool {
    cidrs.iter().any(|raw| ip_matches_cidr(ip, raw.trim()))
}

fn ip_matches_cidr(ip: IpAddr, cidr: &str) -> bool {
    if cidr.is_empty() {
        return false;
    }
    let (addr_str, prefix_opt) = match cidr.split_once('/') {
        Some((a, p)) => (a.trim(), Some(p.trim())),
        None => (cidr, None),
    };
    let Ok(net_ip) = addr_str.parse::<IpAddr>() else {
        return false;
    };
    match (ip, net_ip) {
        (IpAddr::V4(v4), IpAddr::V4(net_v4)) => {
            let prefix: u32 = match prefix_opt {
                Some(p) => match p.parse() {
                    Ok(v) if v <= 32 => v,
                    _ => return false,
                },
                None => 32,
            };
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(v4) & mask) == (u32::from(net_v4) & mask)
        }
        (IpAddr::V6(v6), IpAddr::V6(net_v6)) => {
            let prefix: u32 = match prefix_opt {
                Some(p) => match p.parse() {
                    Ok(v) if v <= 128 => v,
                    _ => return false,
                },
                None => 128,
            };
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            (u128::from(v6) & mask) == (u128::from(net_v6) & mask)
        }
        _ => false,
    }
}

fn header_non_empty<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn parse_groups(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Extrai e valida identidade da usuária aplicando a guarda `trusted_proxy_cidrs`.
pub fn extract_identity(
    config: &Config,
    peer_ip: IpAddr,
    headers: &HeaderMap,
) -> Result<RequestIdentity, AuthError> {
    let remote_user = header_non_empty(headers, "remote-user")
        .or_else(|| header_non_empty(headers, "x-forwarded-user"));
    let remote_groups = header_non_empty(headers, "remote-groups");

    if remote_user.is_some() || remote_groups.is_some() {
        if !is_ip_in_cidrs(peer_ip, &config.trusted_proxy_cidrs) {
            return Err(AuthError::UntrustedProxy);
        }
        if let Some(raw_user) = remote_user {
            if !is_valid_username(raw_user) {
                return Err(AuthError::InvalidUsername);
            }
            let groups = remote_groups.map(parse_groups).unwrap_or_default();
            return Ok(RequestIdentity {
                user_id: raw_user.to_string(),
                groups,
            });
        }
    }

    if config.require_auth {
        return Err(AuthError::Unauthenticated);
    }

    Ok(RequestIdentity {
        user_id: "default".to_string(),
        groups: Vec::new(),
    })
}
