use std::{borrow::Cow, sync::Arc};

use crate::auth::{AuthManager, build_auth_cookie};
use actix_web::{
    App, Error, HttpResponse,
    dev::{ServiceFactory, ServiceRequest},
    get,
    http::header,
    post, delete, web,
};
use duckdb::DuckdbConnectionManager;
use r2d2::ManageConnection;
use serde::{Deserialize, Deserializer};
use uuid::Uuid;

pub fn setup_endpoints<T>(app: App<T>) -> App<T>
where
    T: ServiceFactory<ServiceRequest, Config = (), Error = Error, InitError = ()>,
{
    app.service(new_group)
        .service(login)
        .service(create_user)
        .service(me)
        .service(update_settings)
        .service(join_group)
        .service(create_expense)
        .service(delete_expense)
        .service(remove_member)
        .service(close_group)
}

#[derive(Debug, Deserialize)]
struct NewGroupForm {
    group_name: String,
}

struct PayersVisitor;

impl<'de> serde::de::Visitor<'de> for PayersVisitor {
    type Value = Vec<String>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a map of form fields")
    }

    fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
    where
        M: serde::de::MapAccess<'de>,
    {
        let mut res: Vec<String> = Vec::new();

        while let Some((key, value)) = map.next_entry::<String, String>()? {
            if key == "payers" {
                res.push(value);
            }
        }

        Ok(res)
    }
}

fn deserialize_payers<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_map(PayersVisitor)
}

#[derive(Debug, Deserialize)]
struct CreateExpenseForm {
    description: String,
    amount: f64,
    everyone_pays: Option<String>,
    #[serde(
        default,
        flatten,
        deserialize_with = "deserialize_payers"
    )]
    payers: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GroupSettingsForm {
    enabled: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    name: String,
    reg_number: String,
    account_number: String,
    phone_number: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateUserQuery {
    next: Option<String>,
}

#[post("/api/group/new")]
async fn new_group(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: actix_web::HttpRequest,
    form: web::Form<NewGroupForm>,
) -> HttpResponse {
    log::info!("Request to create new group: {}", form.group_name);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    // 1. Verify authentication and get user_id
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    let tx = conn.transaction().expect("Failed to start transaction");
    
    // 2. Create the group
    let group_id = crate::db::create_group(&tx, form.group_name.clone(), user_id);
    
    // 3. Add the creator as a member
    crate::db::add_member(&tx, group_id, user_id);
    
    tx.commit().expect("Failed to commit group creation");

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{group_id}")))
        .finish()
}

#[post("/api/user/create")]
async fn create_user(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    query: web::Query<CreateUserQuery>,
    form: web::Form<LoginRequest>,
) -> HttpResponse {
    log::info!("Request to create user: {}", form.name);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let tx = conn.transaction().expect("Failed to start transaction");
    let user_id = crate::db::create_user(
        &tx,
        form.name.clone(),
        form.reg_number.clone(),
        form.account_number.clone(),
        form.phone_number.clone(),
    );
    tx.commit().expect("Failed to commit user creation");

    let encrypted_uuid = auth.encrypt_uuid(user_id).expect("Encryption failed");

    let redirect_url = query.next.clone().unwrap_or_else(|| "/".to_string());

    HttpResponse::Found()
        .insert_header((header::LOCATION, redirect_url))
        .cookie(build_auth_cookie(encrypted_uuid))
        .finish()
}

#[post("/api/login")]
async fn login(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: web::Json<LoginRequest>,
) -> HttpResponse {
    log::info!("Login request for user: {}", req.name);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let tx = conn.transaction().expect("Failed to start transaction");
    let user_id = crate::db::create_user(
        &tx,
        req.name.clone(),
        req.reg_number.clone(),
        req.account_number.clone(),
        req.phone_number.clone(),
    );
    tx.commit().expect("Failed to commit login/user creation");

    let encrypted_uuid = match auth.encrypt_uuid(user_id) {
        Ok(s) => s,
        Err(_) => {
            return HttpResponse::InternalServerError().finish();
        }
    };

    let mut response = HttpResponse::Ok();
    response.cookie(build_auth_cookie(encrypted_uuid.clone()));
    response.json(serde_json::json!({ "status": "success", "user_id": user_id }))
}

#[get("/api/me")]
async fn me(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: actix_web::HttpRequest,
) -> HttpResponse {
    log::info!("Request to get 'me' info");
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

                let user_name: Option<String> = crate::db::fetch_user_name(&conn, user_id);

                if let Some(name) = user_name {
                    return HttpResponse::Ok()
                        .json(serde_json::json!({ "user_id": user_id, "name": name }));
                }
            }
            Err(_) => {
                return HttpResponse::Unauthorized().finish();
            }
        }
    }

    HttpResponse::Unauthorized().finish()
}

#[post("/api/group/{uuid}/settings/update")]
async fn update_settings(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    req: actix_web::HttpRequest,
    path: web::Path<Uuid>,
    form: web::Form<GroupSettingsForm>,
) -> HttpResponse {
    let group_id = path.into_inner();
    log::info!("Request to update settings for group: {}", group_id);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    // 1. Verify authentication and user existence
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    let new_enabled = form.enabled.is_some();

    let tx = conn.transaction().expect("Failed to start transaction");

    crate::db::update_invite_status(&tx, group_id, new_enabled);
    tx.commit().expect("Failed to commit settings update");

    let mut response = HttpResponse::Found();
    response.insert_header((header::LOCATION, format!("/group/{group_id}/settings")));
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
    log::info!("Request to join group: {}", group_id);
    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    // 2. Verify if invitations are enabled
    let enabled: bool = crate::db::fetch_invite_status(&conn, group_id);

    if !enabled {
        return HttpResponse::Forbidden().json(
            serde_json::json!({ "error": "Invitations are disabled for this group" }),
        );
    }

    // 3. Join the group
    let tx = conn.transaction().expect("Failed to start transaction");
    crate::db::join_group(&tx, group_id, user_id);
    tx.commit().expect("Failed to commit group join");

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{group_id}")))
        .finish()
}

#[derive(Debug, Deserialize)]
struct RemoveMemberForm {
    user_id: Uuid,
}

#[post("/api/group/{uuid}/member/remove")]
async fn remove_member(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    path: web::Path<Uuid>,
    req: actix_web::HttpRequest,
    form: web::Form<RemoveMemberForm>,
) -> HttpResponse {
    let group_id = path.into_inner();
    log::info!("Request to remove member {} from group {}", form.user_id, group_id);
    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    // 2. Verify if the user is the creator of the group
    let creator_id = crate::db::fetch_group_creator(&conn, group_id);
    if creator_id != Some(user_id) {
        return HttpResponse::Forbidden().body("Only the group creator can remove members");
    }

    // 3. Remove the member
    if let Err(_) = crate::db::remove_group_member(&conn, group_id, form.user_id) {
        return HttpResponse::InternalServerError().finish();
    }

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{group_id}/settings")))
        .finish()
}

#[post("/api/group/{uuid}/close")]
async fn close_group(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    path: web::Path<Uuid>,
    req: actix_web::HttpRequest,
) -> HttpResponse {
    let group_id = path.into_inner();
    log::info!("Request to close group: {}", group_id);
    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    // 2. Verify if the user is the creator of the group
    let creator_id = crate::db::fetch_group_creator(&conn, group_id);
    if creator_id != Some(user_id) {
        return HttpResponse::Forbidden().body("Only the group creator can close the group");
    }

    // 3. Close the group (cascade delete)
    if let Err(_) = crate::db::close_group(&mut conn, group_id) {
        return HttpResponse::InternalServerError().finish();
    }

    HttpResponse::Found()
        .insert_header((header::LOCATION, "/"))
        .finish()
}

#[delete("/api/expense/{uuid}")]
async fn delete_expense(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    path: web::Path<Uuid>,
    req: actix_web::HttpRequest,
) -> HttpResponse {
    let expense_id = path.into_inner();
    log::info!("Request to delete expense: {}", expense_id);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    // 2. Verify the user is allowed to delete
    let group_id: Option<Uuid> = conn.query_row(
        "SELECT group_id FROM expenses WHERE id = ?",
        [expense_id],
        |row| row.get(0),
    ).ok().flatten();

    let group_id = match group_id {
        Some(id) => id,
        None => return HttpResponse::NotFound().body("Expense not found"),
    };

    if !crate::db::is_group_member(&conn, group_id, user_id) {
        return HttpResponse::Forbidden().body("You are not a member of the group");
    }

    // 3. Delete expense
    if let Err(_) = crate::db::delete_expense(&mut conn, expense_id) {
        return HttpResponse::InternalServerError().finish();
    }

    HttpResponse::Ok().body("Expense deleted")
}

#[post("/api/expense/{uuid}/create")]
async fn create_expense(
    db: web::Data<Arc<DuckdbConnectionManager>>,
    auth: web::Data<Arc<AuthManager>>,
    path: web::Path<Uuid>,
    req: actix_web::HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    let group_id = path.into_inner();
    log::info!("Request to create expense for group: {}", group_id);
    let mut conn = match db.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };

    // 1. Verify authentication
    let cookie = req.cookie("auth_token");
    let user_id = match cookie {
        Some(c) => match auth.decrypt_uuid(&c.value()) {
            Ok(id) => id,
            Err(_) => return HttpResponse::Unauthorized().finish(),
        },
        None => return HttpResponse::Unauthorized().finish(),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(actix_web::cookie::Cookie::build("auth_token", "").path("/").max_age(actix_web::cookie::time::Duration::ZERO).finish())
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    // Manually deserialize the form body using serde_urlencoded
    let form: CreateExpenseForm = match serde_urlencoded::from_bytes(&body) {
        Ok(f) => f,
        Err(e) => {
            println!("Form deserialization error: {}", e);
            return HttpResponse::BadRequest().body(format!("Form error: {}", e));
        },
    };

    let amount = form.amount;

    // 3. Determine who pays (fetch before starting transaction to avoid borrow conflict)
    let payers = if form.everyone_pays.is_some() {
        crate::db::fetch_group_member_ids(&conn, group_id)
    } else {
        form.payers.iter().filter_map(|p| Uuid::parse_str(p).ok()).collect()
    };

    if payers.is_empty() {
        return HttpResponse::BadRequest().body("No payers selected");
    }

    let tx = conn.transaction().expect("Failed to start transaction");

    // 2. Create the expense
    let expense_id = crate::db::create_expense(&tx, group_id, user_id, Some(form.description.clone()), amount);

    let share_amount = amount / payers.len() as f64;

    // 4. Create shares
    for payer_id in payers {
        crate::db::add_expense_share(&tx, expense_id, payer_id, share_amount);
    }

    tx.commit().expect("Failed to commit expense creation");

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{group_id}")))
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, test, web};
    use std::sync::Arc;

    #[actix_web::test]
    async fn test_new_group_adds_creator() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        {
            let mut conn = pool.connect().expect("Failed to connect to DB");
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).expect("Migration failed");
        }

        let user_id = Uuid::new_v4();
        {
            let conn = pool.connect().expect("Failed to connect to DB");
            conn.execute(
                "INSERT INTO users (id, name, reg_number, account_number) VALUES (?, ?, ?, ?)",
                (user_id, "Creator", "1", "1"),
            )
            .expect("Insert user failed");
        }

        let token = auth_manager
            .encrypt_uuid(user_id)
            .expect("Encryption failed");

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(new_group),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/api/group/new")
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .set_form(&[("group_name", "My New Group")])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);

        // Verify that the user is a member of the newly created group
        let conn = pool.connect().expect("Failed to connect to DB");
        let group_id: Uuid = conn
            .query_row(
                "SELECT id FROM groups WHERE name = ?",
                ["My New Group"],
                |row| row.get(0),
            )
            .expect("Failed to fetch group id");

        let is_member: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?)",
                [group_id, user_id],
                |row| row.get(0),
            )
            .expect("Failed to check membership");

        assert!(is_member, "Creator should be added to the group members");
    }

    #[actix_web::test]
    async fn test_create_user() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        // Initialize database
        {
            let mut conn = pool.connect().expect("Failed to connect to DB");
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).expect("Migration failed");
        }

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_user),
        )
        .await;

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
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(me),
        )
        .await;

        let req = test::TestRequest::get().uri("/api/me").to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::UNAUTHORIZED);
    }

    async fn setup_expense_test() -> (Arc<DuckdbConnectionManager>, Arc<AuthManager>, Uuid, Uuid, Uuid, String) {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        {
            let mut conn = pool.connect().expect("Failed to connect to DB");
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).expect("Migration failed");
        }

        let user_id = Uuid::new_v4();
        let group_id = Uuid::new_v4();
        let other_user_id = Uuid::new_v4();

        {
            let conn = pool.connect().expect("Failed to connect to DB");
            conn.execute(
                "INSERT INTO groups (id, name) VALUES (?, ?)",
                (group_id, "Test Group"),
            )
            .expect("Insert group failed");
            conn.execute(
                "INSERT INTO users (id, name, reg_number, account_number) VALUES (?, ?, ?, ?)",
                (user_id, "User 1", "1", "1"),
            )
            .expect("Insert user 1 failed");
            conn.execute(
                "INSERT INTO users (id, name, reg_number, account_number) VALUES (?, ?, ?, ?)",
                (other_user_id, "User 2", "2", "2"),
            )
            .expect("Insert user 2 failed");
            conn.execute(
                "INSERT INTO group_members (group_id, user_id) VALUES (?, ?)",
                (group_id, user_id),
            )
            .expect("Insert member 1 failed");
            conn.execute(
                "INSERT INTO group_members (group_id, user_id) VALUES (?, ?)",
                (group_id, other_user_id),
            )
            .expect("Insert member 2 failed");
        }

        let token = auth_manager
            .encrypt_uuid(user_id)
            .expect("Encryption failed");

        (pool, auth_manager, user_id, group_id, other_user_id, token)
    }

    #[actix_web::test]
    async fn test_create_expense_everyone_pays() {
        let (pool, auth_manager, _user_id, group_id, _other_user_id, token) = setup_expense_test().await;

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_expense),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/api/expense/{}/create", group_id))
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .set_form(&[
                ("description", "Everyone Pays Dinner".to_string()),
                ("amount", "100.0".to_string()),
                ("everyone_pays", "on".to_string()),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);
    }

    #[actix_web::test]
    async fn test_create_expense_single_payer() {
        let (pool, auth_manager, _user_id, group_id, other_user_id, token) = setup_expense_test().await;

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_expense),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/api/expense/{}/create", group_id))
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .set_form(&[
                ("description", "Single Payer Dinner".to_string()),
                ("amount", "100.0".to_string()),
                ("payers", other_user_id.to_string()),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);
    }

    #[actix_web::test]
    async fn test_create_expense_multiple_payers() {
        let (pool, auth_manager, user_id, group_id, other_user_id, token) = setup_expense_test().await;

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_expense),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/api/expense/{}/create", group_id))
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .set_form(&[
                ("description", "Multi Payer Dinner".to_string()),
                ("amount", "100.0".to_string()),
                ("payers", user_id.to_string()),
                ("payers", other_user_id.to_string()),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);
    }

    #[actix_web::test]
    async fn test_create_expense_no_payers() {
        let (pool, auth_manager, _user_id, group_id, _other_user_id, token) = setup_expense_test().await;

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_expense),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/api/expense/{}/create", group_id))
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .set_form(&[
                ("description", "No Payer Dinner".to_string()),
                ("amount", "100.0".to_string()),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::BAD_REQUEST);
    }


    #[actix_web::test]
    async fn test_cookie_contains_user_uuid() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(AuthManager::new([0u8; 32]));

        {
            let mut conn = pool.connect().expect("Failed to connect to DB");
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).expect("Migration failed");
        }

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(create_user),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/api/user/create")
            .set_form(&[
                ("name", "Cookie Test"),
                ("reg_number", "101"),
                ("account_number", "202"),
                ("phone_number", "303"),
            ])
            .to_request();

        let resp = test::call_service(&app, req).await;

        let set_cookie_header = resp.response().headers().get(header::SET_COOKIE);
        assert!(
            set_cookie_header.is_some(),
            "Set-Cookie header should be present"
        );

        let cookie_str = set_cookie_header
            .expect("Set-Cookie header missing")
            .to_str()
            .expect("Cookie header not valid UTF-8");
        let cookie =
            actix_web::cookie::Cookie::parse(cookie_str).expect("Cookie should be parseable");
        let token = cookie.value();

        let decrypted_uuid = auth_manager
            .decrypt_uuid(token)
            .expect("Token should be decryptable");

        let conn = pool.connect().expect("Failed to connect to DB");
        let user_name: String = conn
            .query_row(
                "SELECT name FROM users WHERE id = ?",
                [decrypted_uuid],
                |row| row.get(0),
            )
            .expect("User should exist in database");

        assert_eq!(user_name, "Cookie Test");
    }
}
