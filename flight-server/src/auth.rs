//! API-key authentication middleware for the Flight SQL server.
//!
//! When `FLIGHT_API_KEY` is set, every request must carry an
//! `Authorization: Bearer <key>` header, otherwise it is rejected with
//! HTTP 401 (which gRPC clients surface as UNAUTHENTICATED).
//!
//! If `FLIGHT_API_KEY` is unset, the layer is a transparent pass-through.

use futures::future::{ready, Either, Ready};
use http::{header, Request, Response, StatusCode};
use std::sync::Arc;
use std::task::{Context, Poll};
use tower::{Layer, Service};

#[derive(Clone)]
pub struct ApiKeyLayer {
    key: Option<Arc<str>>,
}

impl ApiKeyLayer {
    pub fn new(key: Option<String>) -> Self {
        Self {
            key: key.map(Arc::from),
        }
    }
}

impl<S> Layer<S> for ApiKeyLayer {
    type Service = ApiKeyService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        ApiKeyService {
            inner,
            key: self.key.clone(),
        }
    }
}

#[derive(Clone)]
pub struct ApiKeyService<S> {
    inner: S,
    key: Option<Arc<str>>,
}

fn unauthorized() -> Response<tonic::body::Body> {
    let mut res = Response::new(tonic::body::Body::empty());
    *res.status_mut() = StatusCode::UNAUTHORIZED;
    res.headers_mut().insert(
        "grpc-message",
        header::HeaderValue::from_static("invalid or missing API key"),
    );
    res
}

impl<S, B> Service<Request<B>> for ApiKeyService<S>
where
    S: Service<Request<B>, Response = Response<tonic::body::Body>>,
{
    type Response = Response<tonic::body::Body>;
    type Error = S::Error;
    type Future = Either<S::Future, Ready<Result<Response<tonic::body::Body>, S::Error>>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: Request<B>) -> Self::Future {
        if let Some(key) = &self.key {
            let authorized = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .map(str::trim)
                == Some(key.as_ref());

            if !authorized {
                return Either::Right(ready(Ok(unauthorized())));
            }
        }
        Either::Left(self.inner.call(req))
    }
}
