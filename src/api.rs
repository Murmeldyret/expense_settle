use std::sync::Arc;

use actix_web::{
    App, Error, HttpResponse,
    dev::{ServiceFactory, ServiceRequest},
    http::header,
    get, post, web,
};
use crate::auth::AuthManager;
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
        .service(me)
}

#[derive(Debug, Deserialize)]
struct NewGroupForm {
    group_name: String,
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    name: String,
    reg_number: String,
    account_number: String,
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

#[post("/api/login")]
async fn login(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<AuthManager>,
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
            "INSERT INTO users (name, reg_number, account_number) VALUES (?, ?, ?) RETURNING id;",
            [
                req.name.clone(),
                req.reg_number.clone(),
                req.account_number.clone(),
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
        actix_web::cookie::Cookie::build("auth_token", encrypted_uuid)
            .path("/")
            .http_only(true)
            .finish(),
    );
    response.json(serde_json::json!({ "status": "success", "user_id": user_id }))
}

#[get("/api/me")]
async fn me(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<AuthManager>,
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
