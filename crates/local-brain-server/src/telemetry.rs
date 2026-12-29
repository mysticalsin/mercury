//! Enterprise observability: Kubernetes `/healthz`, `/readyz`, Prometheus `/metrics`,
//! `x-request-id` correlation middleware, and pure-Rust JSON structured logging (zero `tracing-serde`).

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::Utc;
use crew_core::Store;
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;
use uuid::Uuid;
use workspace_core::tenant::DeploymentMode;

/// Process-wide atomic telemetry counters + readiness/drain state.
#[derive(Debug)]
pub struct Metrics {
    started_at: Instant,
    deployment_mode: DeploymentMode,
    draining: AtomicBool,
    http_requests_total: AtomicU64,
    http_requests_403_total: AtomicU64,
    http_requests_429_total: AtomicU64,
    http_requests_5xx_total: AtomicU64,
    http_in_flight: AtomicU64,
    unlock_failures_total: AtomicU64,
}

impl Metrics {
    pub fn new(deployment_mode: DeploymentMode) -> Arc<Self> {
        Arc::new(Self {
            started_at: Instant::now(),
            deployment_mode,
            draining: AtomicBool::new(false),
            http_requests_total: AtomicU64::new(0),
            http_requests_403_total: AtomicU64::new(0),
            http_requests_429_total: AtomicU64::new(0),
            http_requests_5xx_total: AtomicU64::new(0),
            http_in_flight: AtomicU64::new(0),
            unlock_failures_total: AtomicU64::new(0),
        })
    }

    pub fn deployment_mode(&self) -> DeploymentMode {
        self.deployment_mode
    }

    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub fn set_draining(&self, draining: bool) {
        self.draining.store(draining, Ordering::Release);
    }

    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::Acquire)
    }

    pub fn inc_unlock_failure(&self) {
        self.unlock_failures_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn render_prometheus(&self) -> String {
        let total = self.http_requests_total.load(Ordering::Relaxed);
        let forbidden = self.http_requests_403_total.load(Ordering::Relaxed);
        let throttled = self.http_requests_429_total.load(Ordering::Relaxed);
        let errors = self.http_requests_5xx_total.load(Ordering::Relaxed);
        let inflight = self.http_in_flight.load(Ordering::Relaxed);
        let unlock_fails = self.unlock_failures_total.load(Ordering::Relaxed);
        let draining = u64::from(self.is_draining());
        let uptime = self.uptime_seconds();
        let mode = self.deployment_mode.as_str();
        let version = env!("CARGO_PKG_VERSION");

        format!(
            concat!(
                "# HELP mercury_build_info Mercury build and deployment mode metadata.\n",
                "# TYPE mercury_build_info gauge\n",
                "mercury_build_info{{version=\"{version}\",mode=\"{mode}\"}} 1\n",
                "# HELP mercury_uptime_seconds Process uptime in seconds.\n",
                "# TYPE mercury_uptime_seconds gauge\n",
                "mercury_uptime_seconds {uptime}\n",
                "# HELP mercury_draining Whether the server is draining for graceful shutdown (1 = draining).\n",
                "# TYPE mercury_draining gauge\n",
                "mercury_draining {draining}\n",
                "# HELP mercury_http_in_flight Current number of active HTTP requests.\n",
                "# TYPE mercury_http_in_flight gauge\n",
                "mercury_http_in_flight {inflight}\n",
                "# HELP mercury_http_requests_total Total HTTP requests handled.\n",
                "# TYPE mercury_http_requests_total counter\n",
                "mercury_http_requests_total {total}\n",
                "# HELP mercury_http_requests_403_total Total HTTP 403 Forbidden security rejections.\n",
                "# TYPE mercury_http_requests_403_total counter\n",
                "mercury_http_requests_403_total {forbidden}\n",
                "# HELP mercury_http_requests_429_total Total HTTP 429 Too Many Requests throttled responses.\n",
                "# TYPE mercury_http_requests_429_total counter\n",
                "mercury_http_requests_429_total {throttled}\n",
                "# HELP mercury_http_requests_5xx_total Total HTTP 5xx server error responses.\n",
                "# TYPE mercury_http_requests_5xx_total counter\n",
                "mercury_http_requests_5xx_total {errors}\n",
                "# HELP mercury_note_unlock_failures_total Failed locked-note passphrase attempts.\n",
                "# TYPE mercury_note_unlock_failures_total counter\n",
                "mercury_note_unlock_failures_total {unlock_fails}\n",
            ),
            version = version,
            mode = mode,
            uptime = uptime,
            draining = draining,
            inflight = inflight,
            total = total,
            forbidden = forbidden,
            throttled = throttled,
            errors = errors,
            unlock_fails = unlock_fails,
        )
    }
}

#[derive(Clone)]
pub struct ProbeState {
    pub metrics: Arc<Metrics>,
    pub store: Option<Arc<Store>>,
}

/// Unauthenticated liveness, readiness, and Prometheus metrics endpoints
/// intended for Kubernetes kubelet probes and Prometheus scraping (never leak host paths).
pub fn probe_routes(metrics: Arc<Metrics>, store: Option<Arc<Store>>) -> Router {
    let state = ProbeState { metrics, store };
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(prometheus_metrics))
        .with_state(state)
}

async fn healthz(State(st): State<ProbeState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        axum::Json(json!({
            "status": "ok",
            "app": "mercury",
            "version": env!("CARGO_PKG_VERSION"),
            "mode": st.metrics.deployment_mode().as_str(),
            "uptimeSeconds": st.metrics.uptime_seconds(),
        })),
    )
}

async fn readyz(State(st): State<ProbeState>) -> Response {
    if st.metrics.is_draining() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({
                "status": "draining",
                "mode": st.metrics.deployment_mode().as_str(),
            })),
        )
            .into_response();
    }
    if let Some(store) = st.store.clone() {
        let ping = tokio::task::spawn_blocking(move || {
            store.read(|db| {
                let one: i64 = db.query_row("SELECT 1", [], |r| r.get(0))?;
                Ok(one == 1)
            })
        })
        .await;
        match ping {
            Ok(Ok(true)) => {}
            _ => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(json!({
                        "status": "unready",
                        "reason": "database_unavailable",
                    })),
                )
                    .into_response();
            }
        }
    }
    (
        StatusCode::OK,
        axum::Json(json!({
            "status": "ready",
            "mode": st.metrics.deployment_mode().as_str(),
            "uptimeSeconds": st.metrics.uptime_seconds(),
        })),
    )
        .into_response()
}

async fn prometheus_metrics(State(st): State<ProbeState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
        )],
        st.metrics.render_prometheus(),
    )
}

struct InFlightGuard(Arc<Metrics>);
impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.http_in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Correlates every HTTP request with an `x-request-id`, updates Prometheus metrics,
/// and emits a structured log line with query strings stripped (so `/?k=<token>` never leaks).
pub async fn request_trace_middleware(
    State(metrics): State<Arc<Metrics>>,
    mut req: Request,
    next: Next,
) -> Response {
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic()))
        .map(String::from)
        .unwrap_or_else(|| format!("req_{}", &Uuid::new_v4().simple().to_string()[..12]));
    // Store the correlated trace ID in `x-mercury-trace-id` without fabricating a client
    // `x-request-id` idempotency nonce (which `crew/people.rs` validates strictly for replays).
    if let Ok(hv) = HeaderValue::from_str(&request_id) {
        req.headers_mut().insert("x-mercury-trace-id", hv);
    }

    let method = req.method().as_str().to_string();
    // Never include URI query strings in logs (protects `/?k=<launch_token>` and OAuth `code=`).
    let path = req.uri().path().to_string();
    let tenant_hint = req
        .headers()
        .get("x-tenant-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("tnt_local")
        .to_string();

    metrics.http_in_flight.fetch_add(1, Ordering::Relaxed);
    let _guard = InFlightGuard(metrics.clone());
    let started = Instant::now();

    let mut resp = next.run(req).await;
    let status = resp.status().as_u16();
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

    metrics.http_requests_total.fetch_add(1, Ordering::Relaxed);
    if status == 403 {
        metrics.http_requests_403_total.fetch_add(1, Ordering::Relaxed);
    } else if status == 429 {
        metrics.http_requests_429_total.fetch_add(1, Ordering::Relaxed);
    } else if status >= 500 {
        metrics.http_requests_5xx_total.fetch_add(1, Ordering::Relaxed);
    }

    if let Ok(hv) = HeaderValue::from_str(&request_id) {
        resp.headers_mut().insert("x-request-id", hv);
    }

    if path != "/healthz" && path != "/readyz" && path != "/metrics" {
        tracing::info!(
            request_id = %request_id,
            tenant_id = %tenant_hint,
            method = %method,
            path = %path,
            status = status,
            elapsed_ms = (elapsed_ms * 100.0).round() / 100.0,
            "http_request"
        );
    }

    resp
}

// ---- Pure-Rust JSON log formatter (zero tracing-serde dependency) ----

struct JsonFieldVisitor(Map<String, Value>);

impl Visit for JsonFieldVisitor {
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().to_string(), json!(value));
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().to_string(), json!(value));
    }
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.0.insert(field.name().to_string(), json!(value));
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().to_string(), json!(value));
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_string(), json!(value));
    }
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_string(), json!(format!("{value:?}")));
    }
}

/// Pure-Rust single-line NDJSON formatter for SIEM/ELK/Datadog ingestion without `tracing-serde`.
pub struct JsonLogFormat;

impl<S, N> FormatEvent<S, N> for JsonLogFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut visitor = JsonFieldVisitor(Map::new());
        event.record(&mut visitor);
        let meta = event.metadata();
        let mut obj = Map::new();
        obj.insert("ts".into(), json!(Utc::now().to_rfc3339()));
        obj.insert("level".into(), json!(meta.level().as_str()));
        obj.insert("target".into(), json!(meta.target()));
        if let Some(msg) = visitor.0.remove("message") {
            obj.insert("msg".into(), msg);
        }
        if !visitor.0.is_empty() {
            obj.insert("fields".into(), Value::Object(visitor.0));
        }
        let line = serde_json::to_string(&Value::Object(obj)).unwrap_or_else(|_| "{}".into());
        writeln!(writer, "{line}")
    }
}

/// Initializes structured stderr logging (`MERCURY_LOG_FORMAT=json` for NDJSON, default human).
pub fn init_logging(format: Option<&str>) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let chosen = format
        .map(str::to_string)
        .or_else(|| std::env::var("MERCURY_LOG_FORMAT").ok())
        .unwrap_or_else(|| "text".into());
    if chosen.eq_ignore_ascii_case("json") {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .event_format(JsonLogFormat)
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .try_init();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prometheus_metrics_render_contains_expected_series() {
        let m = Metrics::new(DeploymentMode::OnPremSilo);
        m.inc_unlock_failure();
        m.set_draining(true);
        let text = m.render_prometheus();
        assert!(text.contains("mercury_build_info{version="));
        assert!(text.contains("mode=\"on-prem\""));
        assert!(text.contains("mercury_draining 1"));
        assert!(text.contains("mercury_note_unlock_failures_total 1"));
    }
}
