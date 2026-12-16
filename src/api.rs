use std::sync::Arc;

use actix_web::{
    App, Error, HttpResponse,
    dev::{ServiceFactory, ServiceRequest},
    http::header,
    get, post, web,
};
use crate::auth::{AuthManager, build_auth_cookie};
use duckdb::DuckdbConnectionManager;
use r2d2::ManageConnection;
use serde::Deserialize;
use uuid::Uuid;

pub fn setup_endpoints<T>(app: App<T>) -> App<T>
where
    T: ServiceFactory<ServiceRequest, Config = (), Error = Error, InitError = ()>,
{
    app.service(new_group)
        .service(login)
        .service(create_user)
        .service(me)
        .service(toggle_invites)
        .service(join_group)
}

#[derive(Debug, Deserialize)]
struct NewGroupForm {
    group_name: String,
}

#[derive(Debug, Deserialize)]
struct ToggleInvitesForm {
    enabled: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    name: String,
    reg_number: String,
    account_number: String,
    phone_number: Option<String>,
}

#[post("/api/group/new")]
async fn new_group(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    form: web::Form<NewGroupForm>,
) -> HttpResponse {
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let tx = conn.transaction().unwrap();
    let uuid: Uuid = tx
        .query_row(
            "INSERT INTO groups (name) VALUES (?) RETURNING id;",
            [form.group_name.clone()],
            |row| row.get(0),
        )
        .unwrap();
    tx.commit().unwrap();

    let mut response = HttpResponse::Found();
    response.insert_header((header::LOCATION, format!("/group/{uuid}")));
    response.finish()
}

#[post("/api/user/create")]
async fn create_user(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: web::Form<LoginRequest>,
) -> HttpResponse {
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let tx = conn.transaction().unwrap();
    let user_id: Uuid = tx
        .query_row(
            "INSERT INTO users (name, reg_number, account_number, phone_number) VALUES (?, ?, ?, ?) RETURNING id;",
            [
                Some(req.name.clone()),
                Some(req.reg_number.clone()),
                Some(req.account_number.clone()),
                req.phone_number.clone(),
            ],
            |row| row.get(0),
        )
        .unwrap();
    tx.commit().unwrap();

    let encrypted_uuid = match auth.encrypt_uuid(user_id) {
        Ok(s) => s,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let mut response = HttpResponse::Found();
    response.insert_header((header::LOCATION, "/"));
    response.cookie(
        build_auth_cookie(encrypted_uuid.clone()),
    );
    response.finish()
}

#[post("/api/login")]
async fn login(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: web::Json<LoginRequest>,
) -> HttpResponse {
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let tx = conn.transaction().unwrap();
    let user_id: Uuid = tx
        .query_row(
            "INSERT INTO users (name, reg_number, account_number, phone_number) VALUES (?, ?, ?, ?) RETURNING id;",
            [
                Some(req.name.clone()),
                Some(req.reg_number.clone()),
                Some(req.account_number.clone()),
                req.phone_number.clone(),
            ],
            |row| row.get(0),
        )
        .unwrap();
    tx.commit().unwrap();

    let encrypted_uuid = match auth.encrypt_uuid(user_id) {
        Ok(s) => s,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let mut response = HttpResponse::Ok();
    response.cookie(
        build_auth_cookie(encrypted_uuid.clone()),
    );
    response.json(serde_json::json!({ "status": "success", "user_id": user_id }))
}

#[get("/api/me")]
async fn me(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: actix_web::HttpRequest,
) -> HttpResponse {
    let cookie = req.cookie("auth_token");

    if let Some(c) = cookie {
        match auth.decrypt_uuid(&c.value()) {
            Ok(user_id) => {
                let conn = match db.connect() {
                    Ok(c) => c,
                    Err(_) => {
                        return HttpResponse::InternalServerError().finish();
                    }
                };

                let user_name: Option<String> = conn
                    .query_row(
                        "SELECT name FROM users WHERE id = ?",
                        [user_id],
                        |row| row.get(0),
                    )
                    .ok();

                if let Some(name) = user_name {
                    return HttpResponse::Ok().json(serde_json::json!({ "user_id": user_id, "name": name }));
                }
            }
            Err(_) => {
                return HttpResponse::Unauthorized().finish();
            }
        }
    }

    HttpResponse::Unauthorized().finish()
}

#[post("/api/group/{uuid}/toggle-invites")]
async fn toggle_invites(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    path: web::Path<Uuid>,
    form: web::Form<ToggleInvitesForm>,
) -> HttpResponse {
    let group_id = path.into_inner();
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    let new_enabled = form.enabled.is_some();

    let tx = conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO group_invitations (group_id, enabled) VALUES (?, ?)",
        (group_id, new_enabled),
    )
    .unwrap();
    tx.commit().unwrap();

    let mut response = HttpResponse::Found();
    response.insert_header((header::LOCATION, format!("/group/{group_id}")));
    response.finish()
}

#[post("/api/group/{uuid}/join")]
async fn join_group(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    path: web::Path<Uuid>,
    req: actix_web::HttpRequest,
) -> HttpResponse {
    let group_id = path.into_inner();
    
    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    if let Some(c) = cookie {
        if let Ok(user_id) = auth.decrypt_uuid(&c.value()) {
            let mut conn = match db.connect() {
                Ok(c) => c,
                Err(_) => return HttpResponse::InternalServerError().finish(),
            };

            // 2. Verify if invitations are enabled
            let enabled: bool = conn
                .query_row(
                    "SELECT enabled FROM group_invitations WHERE group_id = ? ORDER BY created_at DESC LIMIT 1",
                    [group_id],
                    |row| row.get(0),
                )
                .unwrap_or(false);

            if !enabled {
                return HttpResponse::Forbidden().json(serde_json::json!({ "error": "Invitations are disabled for this group" }));
            }

            // 3. Join the group
            let tx = conn.transaction().unwrap();
            tx.execute(
                "INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?, ?)",
                [group_id, user_id],
            )
            .unwrap();
            tx.commit().unwrap();

            return HttpResponse::Ok().json(serde_json::json!({ "status": "joined" }));
        }
    }

    HttpResponse::Unauthorized().finish()
}


#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{test, web, App};
    use std::sync::Arc;

    #[actix_web::test]
    async fn test_create_user() {
        let pool = Arc::new(DuckdbConnectionManager::file(":memory:").unwrap());
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        // Initialize database
        {
            let mut conn = pool.connect().unwrap();
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).unwrap();
        }

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_user)
        ).await;

        let req = test::TestRequest::post()
            .uri("/api/user/create")
            .set_form(&[
                ("name", "Test User"),
                ("reg_number", "123"),
                ("account_number", "456"),
                ("phone_number", "789"),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert!(resp.status().is_redirection());
    }

    #[actix_web::test]
    async fn test_me_unauthorized() {
        let pool = Arc::new(DuckdbConnectionManager::file(":memory:").unwrap());
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(me)
        ).await;

        let req = test::TestRequest::get().uri("/api/me").to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::UNAUTHORIZED);
    }

    #[actix_web::test]
    async fn test_auth_refresh_middleware() {
        let pool = Arc::new(DuckdbConnectionManager::file(":memory:").unwrap());
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));
        let encrypted_uuid = auth_manager.encrypt_uuid(Uuid::new_v4()).unwrap();

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .wrap(crate::middleware::AuthRefresh)
                .service(me)
        ).await;

        // Test 1: Valid cookie is refreshed
        let req = test::TestRequest::get()
            .uri("/api/me")
            .cookie(actix_web::cookie::Cookie::new("auth_token", encrypted_uuid.clone()))
            .to_request();
        let resp = test::call_service(&app, req).await;
        
        let set_cookie_header = resp.response().headers().get(header::SET_COOKIE);
        assert!(set_cookie_header.is_some(), "Set-Cookie header should be present");
        let header_value = set_cookie_header.unwrap().to_str().unwrap();
        assert!(header_value.contains("auth_token="), "Cookie auth_token should be refreshed");
        assert!(header_value.contains(&encrypted_uuid), "Cookie value should be correct");

        // Test 2: Invalid cookie is NOT refreshed
        let req_invalid = test::TestRequest::get()
            .uri("/api/me")
            .cookie(actix_web::cookie::Cookie::new("auth_token", "invalid_token"))
            .to_request();
        let resp_invalid = test::call_service(&app, req_invalid).await;
        
        let set_cookie_header_invalid = resp_invalid.response().headers().get(header::SET_COOKIE);
        assert!(set_cookie_header_invalid.is_none(), "Set-Cookie header should not be present for invalid cookie");
    }
}

