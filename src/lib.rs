mod access;
pub mod auth;
pub mod avatar;
pub mod base;
pub mod collab;
pub mod domain;
pub mod github;
mod portable;
mod presence;
pub mod protocol;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base::{App, Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, fs, io::Write, net::SocketAddr, path::PathBuf};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bind: SocketAddr,
    pub data: PathBuf,
    pub assets: PathBuf,
    pub origin: String,
    pub trusted_webhooks: Vec<String>,
    #[serde(skip)]
    pub setup_key: Option<String>,
    #[serde(skip)]
    #[doc(hidden)]
    pub generated_key: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from(([127, 0, 0, 1], 7310)),
            data: "data".into(),
            assets: "web/dist".into(),
            origin: String::new(),
            trusted_webhooks: Vec::new(),
            setup_key: None,
            generated_key: false,
        }
    }
}
impl Config {
    pub fn load() -> Result<Self> {
        let mut cfg = match env::var_os("TEN_CONFIG") {
            Some(path) => toml::from_str::<Self>(&fs::read_to_string(path)?)
                .map_err(|_| Error::bad("Invalid TEN_CONFIG file"))?,
            None => Self::default(),
        };
        if let Ok(s) = env::var("TEN_BIND") {
            cfg.bind = s.parse().map_err(|_| Error::bad("Invalid TEN_BIND"))?;
        }
        if let Some(s) = env::var_os("TEN_DATA") {
            cfg.data = s.into();
        }
        if let Some(s) = env::var_os("TEN_ASSETS") {
            cfg.assets = s.into();
        }
        if let Ok(s) = env::var("TEN_ORIGIN") {
            cfg.origin = s;
        }
        if let Ok(s) = env::var("TEN_WEBHOOK_ALLOW_LOCAL") {
            cfg.trusted_webhooks = s
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
        cfg.setup_key = env::var("TEN_SETUP_KEY").ok();
        Ok(cfg)
    }
    fn prepare(&mut self) -> Result<()> {
        if self.origin.is_empty() {
            self.origin = format!("http://{}", self.bind);
        }
        let uri = self
            .origin
            .parse::<Uri>()
            .map_err(|_| Error::bad("Invalid origin"))?;
        if !matches!(uri.scheme_str(), Some("http" | "https"))
            || uri.authority().is_none()
            || uri.path() != "/"
            || uri.query().is_some()
            || self.origin.contains('@')
        {
            return Err(Error::bad(
                "Expected exact browser origin, e.g. https://tickets.example.org",
            ));
        }
        self.origin = self.origin.trim_end_matches('/').to_string();
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.recursive(true).create(&self.data)?;
        if let Ok(assets) = self.assets.canonicalize()
            && self.data.canonicalize()?.starts_with(assets)
        {
            return Err(Error::bad("Data must be outside static assets"));
        }
        Ok(())
    }
    fn prepare_setup(&mut self) -> Result<()> {
        if let Some(s) = self.setup_key.as_ref() {
            if s.len() < 12 || s.len() > 256 {
                return Err(Error::bad(
                    "Use a random TEN_SETUP_KEY of at least 12 characters",
                ));
            }
            return Ok(());
        }
        let path = self.data.join("setup.key");
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let key = match options.open(&path) {
            Ok(mut file) => {
                let key = auth::secret();
                writeln!(file, "{key}")?;
                file.sync_all()?;
                key
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = fs::symlink_metadata(&path)?;
                if !meta.is_file() || meta.len() > 128 {
                    return Err(Error::bad("Invalid setup key file"));
                }
                let key = fs::read_to_string(&path)?.trim().to_string();
                if key.len() != 64 {
                    return Err(Error::bad("Incomplete setup key file"));
                }
                key
            }
            Err(e) => return Err(e.into()),
        };
        self.setup_key = Some(key);
        self.generated_key = true;
        eprintln!(
            "First sign-in: read the private setup key from {}",
            path.display()
        );
        Ok(())
    }
}

pub fn router(config: Config) -> Result<Router> {
    let app = App::open(config)?;
    collab::start_deliveries(&app);
    let dir = &app.config.assets;
    let assets = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
    Ok(Router::new()
        .route("/health", get(health))
        .route("/api/v1/avatar/{user}", get(avatar::show))
        .route("/api/v1/avatar/{user}/public", get(avatar::show_public))
        .route(
            "/api/v1/{op}",
            post(api).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .merge(protocol::router())
        .merge(presence::router())
        .merge(collab::router())
        .merge(github::router())
        .fallback_service(assets)
        .layer(middleware::from_fn_with_state(app.clone(), security))
        .with_state(app))
}

async fn security(State(app): State<App>, req: Request, next: Next) -> Result<Response> {
    let h = req.headers();
    let origin = &app.config.origin;
    let authority = origin.split_once("://").ok_or_else(Error::internal)?.1;
    if h.get_all(header::HOST).iter().count() > 1
        || h.get(header::HOST)
            .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(authority.as_bytes()))
        || req
            .uri()
            .authority()
            .is_some_and(|v| !v.as_str().eq_ignore_ascii_case(authority))
        || h.get_all(header::ORIGIN)
            .iter()
            .any(|o| o.as_bytes() != origin.as_bytes())
    {
        return Err(Error::new(
            "forbidden",
            "Host or Origin does not match TEN_ORIGIN",
        ));
    }
    let api = req.uri().path().starts_with("/api/") || req.uri().path() == "/mcp";
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if api {
        if !h.contains_key(header::CACHE_CONTROL) {
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        }
    } else if !h.contains_key(header::CACHE_CONTROL) {
        // Revalidate static assets via ETag so CDNs (e.g. Cloudflare) and browsers
        // never mix stale JS glue with a newly deployed WASM binary.
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'self'; object-src 'none'; frame-ancestors 'none'"));
    Ok(res)
}
async fn health(State(app): State<App>) -> Result<Json<Value>> {
    app.db
        .call(|tx| {
            let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            Ok(Json(
                json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"schema":version}),
            ))
        })
        .await
}
async fn api(
    State(app): State<App>,
    Path(op): Path<String>,
    headers: HeaderMap,
    body: std::result::Result<Json<Value>, JsonRejection>,
) -> Result<Response> {
    let Json(mut args) = body.map_err(|_| Error::bad("Expected application/json (max 256 KiB)"))?;
    if let Some(h) = headers.get("idempotency-key") {
        let key = h
            .to_str()
            .map_err(|_| Error::bad("Invalid Idempotency-Key"))?;
        if !args.is_object() || args.get("idempotency_key").is_some_and(|x| x != key) {
            return Err(Error::bad("Inconsistent idempotency key"));
        }
        args["idempotency_key"] = json!(key);
    }
    let (v, cookie) = auth::handle(&app, &headers, op, args).await?;
    let mut res = Json(v).into_response();
    if let Some(value) = cookie {
        let max_age = if value.is_empty() { 0 } else { 14 * 86400 };
        let secure = if app.config.origin.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        let s = format!(
            "{}={value}; Path=/; Max-Age={max_age}; SameSite=Strict; HttpOnly{secure}",
            auth::COOKIE
        );
        res.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&s).map_err(|_| Error::internal())?,
        );
    }
    Ok(res)
}
