use actix_web::{
    body::BoxBody,
    dev::{forward_ready, Service, ServiceRequest, ServiceResponse, Transform},
};
use futures_util::future::{LocalBoxFuture, ready, Ready};
use crate::auth::{AuthManager, build_auth_cookie};
use actix_web::web::Data;
use std::sync::Arc;

pub struct AuthRefresh;

impl<S> Transform<S, ServiceRequest> for AuthRefresh
where
    S: Service<ServiceRequest, Response = ServiceResponse<BoxBody>, Error = actix_web::Error>,
    S::Future: 'static,
{
    type Response = ServiceResponse<BoxBody>;
    type Error = actix_web::Error;
    type Transform = AuthRefreshMiddleware<S>;
    type InitError = ();
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ready(Ok(AuthRefreshMiddleware { service }))
    }
}

pub struct AuthRefreshMiddleware<S> {
    service: S,
}

impl<S> Service<ServiceRequest> for AuthRefreshMiddleware<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<BoxBody>, Error = actix_web::Error>,
    S::Future: 'static,
{
    type Response = ServiceResponse<BoxBody>;
    type Error = actix_web::Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let auth_manager = req.app_data::<Data<Arc<AuthManager>>>().cloned();
        let path = req.path().to_string();
        
        let fut = self.service.call(req);

        Box::pin(async move {
            let mut res = fut.await?;
            
            if let Some(auth_manager) = auth_manager {
                if path != "/user/add" && path != "/api/user/create" {
                    if let Some(cookie) = res.request().cookie("auth_token") {
                        if auth_manager.decrypt_uuid(cookie.value()).is_ok() {
                            res.response_mut().add_cookie(
                                &build_auth_cookie(cookie.value().to_string())
                            ).unwrap_or_default();
                        }
                    }
                }
            }
            
            Ok(res)
        })
    }
}
