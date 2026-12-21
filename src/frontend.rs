use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use actix_web::{
    App, Error, HttpRequest, HttpResponse, Responder,
    dev::{ServiceFactory, ServiceRequest},
    get,
    http::header,
    post, web,
};
use duckdb::DuckdbConnectionManager;
use maud::{DOCTYPE, html};
use r2d2::ManageConnection;
use uuid::Uuid;

pub fn setup_endpoints<T>(app: App<T>) -> App<T>
where
    T: ServiceFactory<ServiceRequest, Config = (), Error = Error, InitError = ()>,
{
    app.service(index)
        .service(style)
        .service(script)
        .service(group)
        .service(join_group)
        .service(settings)
        .service(expense_new)
        .service(user_add)
}

#[get("/")]
async fn index(_db: web::Data<Arc<DuckdbConnectionManager>>, req: HttpRequest) -> impl Responder {
    if req.cookie("auth_token").is_none() {
        return HttpResponse::Found()
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    let header = templates::header("Create new group");
    let form = templates::new_group_form();
    let full_markup = html! {
        (DOCTYPE)
        html {
            head { (header) }
            body { (form) }
        }
    };
    HttpResponse::Ok().body(full_markup)
}

#[get("/style.css")]
async fn style() -> impl Responder {
    let path: PathBuf = "public/style.css"
        .parse()
        .expect("Failed to parse style.css path");
    let content = fs::read_to_string(path).expect("Failed to read style.css");
    HttpResponse::Ok().content_type("text/css").body(content)
}

#[get("/script.js")]
async fn script() -> impl Responder {
    let path: PathBuf = "public/script.js"
        .parse()
        .expect("Failed to parse script.js path");
    let content = fs::read_to_string(path).expect("Failed to read script.js");
    HttpResponse::Ok()
        .content_type("application/javascript")
        .body(content)
}

#[get("/group/{uuid}")]
async fn group(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
) -> impl Responder {
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };

    let uuid: Uuid = req
        .match_info()
        .get("uuid")
        .expect("Missing uuid parameter")
        .parse()
        .expect("Invalid uuid format");

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError()
                .body("Failed to connect to database for group page");
        }
    };

    if !crate::db::is_group_member(&conn, uuid, user_id) {
        return HttpResponse::Forbidden().body("You are not a member of this group");
    }

    let group_name = crate::db::fetch_group_name(&conn, uuid);
    let invite_enabled = crate::db::fetch_invite_status(&conn, uuid);
    let expenses = crate::db::fetch_group_expenses(&conn, uuid);
    let shares = crate::db::fetch_group_shares(&conn, uuid);
    let user_state = crate::db::fetch_user_current_state(&conn, user_id);

    let mut shares_map: HashMap<Uuid, Vec<(String, f64)>> = HashMap::new();
    for share in &shares {
        shares_map
            .entry(share.expense_id)
            .or_insert_with(Vec::new)
            .push((share.user_name.clone(), share.amount_covered));
    }

    let expenses_with_shares: Vec<crate::db::ExpenseWithShares> = expenses
        .into_iter()
        .map(|e| crate::db::ExpenseWithShares {
            id: e.id,
            description: e.description,
            amount: e.amount,
            source_name: e.source_name,
            created_at: e.created_at,
            contributors: shares_map.remove(&e.id).unwrap_or_default(),
        })
        .collect();

    let header = templates::header(&format!("Group: {}", group_name));
    let user_state_markup = templates::user_state(user_state);
    let expense_list = templates::expense_list(uuid, &expenses_with_shares);

    let domain = req
        .headers()
        .get("Host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost");
    let join_link = templates::join_link(format!("http://{}/group/{}/join", domain, uuid));
    let settings_link = templates::settings_link(uuid);

    let full_markup = html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                div.container {
                    (user_state_markup)
                    (expense_list)
                }
                footer {
                    div.container {
                        @if invite_enabled {
                            (join_link)
                            hr;
                        }
                        (settings_link)
                    }
                }
            }
        }
    };

    HttpResponse::Ok().body(full_markup)
}

#[get("/group/{uuid}/join")]
async fn join_group(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> impl Responder {
    let group_id = path.into_inner();

    // 1. Verify authentication
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            let next = format!("/group/{}/join", group_id);
            return HttpResponse::Found()
                .insert_header((header::LOCATION, format!("/user/add?next={}", next)))
                .finish();
        }
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => {
            let next = format!("/group/{}/join", group_id);
            return HttpResponse::Found()
                .insert_header((header::LOCATION, format!("/user/add?next={}", next)))
                .finish();
        }
    };

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    if crate::db::is_group_member(&conn, group_id, user_id) {
        return HttpResponse::Found()
            .insert_header((header::LOCATION, format!("/group/{}", group_id)))
            .finish();
    }

    let group_name = crate::db::fetch_group_name(&conn, group_id);
    let creator_id = crate::db::fetch_group_creator(&conn, group_id);
    let creator_name = match creator_id {
        Some(id) => crate::db::fetch_user_name(&conn, id).unwrap_or_else(|| "Unknown".to_string()),
        None => "Unknown".to_string(),
    };

    let header = templates::header("Join Group");
    let page = templates::join_page(group_name, creator_name, group_id);

    HttpResponse::Ok().body(html! {
        (DOCTYPE)
        html {
            head { (header) }
            body { (page) }
        }
    })
}

#[get("/group/{uuid}/settings")]
async fn settings(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
) -> impl Responder {
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };

    let uuid: Uuid = req
        .match_info()
        .get("uuid")
        .expect("Missing uuid parameter")
        .parse()
        .expect("Invalid uuid format");

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError()
                .body("Failed to connect to database for settings page");
        }
    };

    if !crate::db::is_group_member(&conn, uuid, user_id) {
        return HttpResponse::Forbidden().body("You are not a member of this group");
    }

    let group_name = crate::db::fetch_group_name(&conn, uuid);
    let invite_enabled = crate::db::fetch_invite_status(&conn, uuid);
    let members = crate::db::fetch_group_member_identities(&conn, uuid);
    let creator_id = crate::db::fetch_group_creator(&conn, uuid);

    let header = templates::header(&format!("Settings: {}", group_name));
    let member_list = templates::member_list(&members, user_id, creator_id, uuid);
    let invite_toggle = templates::invite_toggle(invite_enabled);
    let back_link = templates::back_link(uuid);

    let full_markup = html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                div.container {
                    (member_list)
                    hr;
                    form action=(format!("/api/group/{}/settings/update", uuid)) method="post" {
                        (invite_toggle)
                        div.form-actions {
                            button type="submit" class="btn" { "Save Settings" }
                        }
                    }
                    @if creator_id == Some(user_id) {
                        div.close-group-section {
                            form action=(format!("/api/group/{}/close", uuid)) method="post" onsubmit="return confirm('Are you sure you want to close this group? This will permanently delete all data associated with this group.');" {
                                button type="submit" class="btn-danger" { "Close Group" }
                            }
                        }
                    }
                }
                footer {
                    div.container {
                        (back_link)
                    }
                }
            }
        }
    };

    HttpResponse::Ok().body(full_markup)
}

#[get("/group/{uuid}/expense/new")]
async fn expense_new(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
) -> impl Responder {
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };
    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => {
            return HttpResponse::Found()
                .insert_header((header::LOCATION, "/user/add"))
                .finish();
        }
    };

    let uuid: Uuid = req
        .match_info()
        .get("uuid")
        .expect("Missing uuid parameter")
        .parse()
        .expect("Invalid uuid format");
    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    if !crate::db::is_group_member(&conn, uuid, user_id) {
        return HttpResponse::Forbidden().body("Not a member");
    }

    let members = crate::db::fetch_group_member_identities(&conn, uuid);
    let header = templates::header("Add New Expense");
    let form = templates::expense_new_form(uuid, members);

    HttpResponse::Ok().body(html! {
        (DOCTYPE)
        html {
            head { (header) }
            body { (form) }
        }
    })
}

#[get("/user/add")]
async fn user_add(query: web::Query<std::collections::HashMap<String, String>>) -> impl Responder {
    let next = query.get("next").cloned().unwrap_or_default();
    let header = templates::header("Create User");
    let form = templates::user_add_form(next);
    let full_markup = html! {
        (DOCTYPE)
        html {
            head { (header) }
            body { (form) }
        }
    };
    HttpResponse::Ok().body(full_markup)
}

mod templates {
    use crate::db::ExpenseWithShares;
    use maud::{Markup, html};
    use uuid::Uuid;

    pub fn user_state(state: f64) -> Markup {
        let color = if state < 0.0 {
            "red"
        } else if state > 0.0 {
            "green"
        } else {
            "black"
        };
        let text = if state < 0.0 {
            "You owe: "
        } else if state > 0.0 {
            "You are owed: "
        } else {
            "Your balance is: "
        };

        html! {
            div.user-state-banner {
                p {
                    strong { (text) }
                    span style=(format!("color: {}; font-weight: bold;", color)) { (format!("{:.2}", state.abs())) " kr." }
                }
            }
        }
    }

    pub fn header(title: &str) -> Markup {
        html! {
            meta charset="UTF-8";
            meta name="viewport" content="width=device-width, initial-scale=1.0";
            title { (title) }
            link rel="stylesheet" type="text/css" href="/style.css";
            script src="/script.js" defer {};
        }
    }

    pub fn new_group_form() -> Markup {
        html! {
            div.container {
                h1 { "Create New Group" }
                form action="/api/group/new" method="post" {
                    label for="group_name" { "Group Name" }
                    input id="group_name"
                        name="group_name"
                        required
                        placeholder="Enter group name (e.g., Julefrokost)"
                        type="text";
                    button type="submit" { "Create Group" }
                }
            }
        }
    }

    pub fn user_add_form(next: String) -> Markup {
        let action = if next.is_empty() {
            "/api/user/create".to_string()
        } else {
            format!("/api/user/create?next={}", next)
        };
        html! {
            div.container {
                h1 { "Create Your User" }
                form action=(action) method="post" {
                    label for="name" { "Name" }
                    input id="name" name="name" required type="text";
                    label for="reg_number" { "Registration Number" }
                    input id="reg_number" name="reg_number" required type="text";
                    label for="account_number" { "Account Number" }
                    input id="account_number" name="account_number" required type="text";
                    label for="phone_number" { "Mobile Number (Optional)" }
                    input id="phone_number" name="phone_number" type="text";
                    button type="submit" { "Create User" }
                }
            }
        }
    }

    pub fn expense_new_form(group_uuid: Uuid, members: Vec<(Uuid, String)>) -> Markup {
        html! {
            div.container {
                h1 { "Add New Expense" }
                form id="expense-form" action=(format!("/api/expense/{}/create", group_uuid)) method="post" {
                    label for="description" { "Description" }
                    input id="description" name="description" required type="text";

                    label for="amount" { "Amount" }
                    input id="amount" name="amount" required type="text";

                    div.switch-container {
                        label class="switch" {
                            input id="everyone_pays" type="checkbox" name="everyone_pays" checked onchange="toggleMembers(this)";
                            span.slider { }
                            " Everyone pays"
                        }
                    }

                    div.members_list style="display: none;" {
                        h2 { "Who should pay?" }
                        select id="payers_select" name="payers" multiple disabled {
                            @for (id, name) in members {
                                option value=(id.to_string()) { (name) }
                            }
                        }
                        p.hint { "Hold Ctrl/Cmd to select multiple" }
                    }

                    button type="submit" { "Create Expense" }
                }
            }
        }
    }

    pub fn expense_list(group_uuid: Uuid, expenses: &[ExpenseWithShares]) -> Markup {
        let list = if expenses.is_empty() {
            html! {
                p { "No expenses have been added yet. Be the first to contribute!" }
            }
        } else {
            html! {
                h2 { "Expenses" }
                ul.expense-list {
                    @for e in expenses {
                        li.expense-item {
                            div.expense-top {
                                span.description { (e.description) }
                                span.amount { (format!("{:.2}", e.amount)) " kr." }
                                button.btn-delete onclick=(format!("deleteExpense('{}')", e.id)) { "✕" }
                            }
                            div.expense-bottom {
                                span.user { "Paid by: " (e.source_name) }
                            }
                        }
                    }
                }
            }
        };

        let add_expense_href = format!("/group/{}/expense/new", group_uuid);
        html! {
            div.container {
                (list)
                hr;
                a href=(add_expense_href) class="btn" { "Add New Expense" }
            }
        }
    }

    pub fn list_group_members(group_members: impl Iterator<Item = (String, Uuid)>) -> Markup {
        html! { @for mem in group_members {
            p { (mem.0) }
        }}
    }

    pub fn member_list(
        members: &[(Uuid, String)],
        current_user_id: Uuid,
        creator_id: Option<Uuid>,
        group_uuid: Uuid,
    ) -> Markup {
        html! {
            div.members-section {
                h2 { "Group Members" }
                ul {
                    @for (id, name) in members {
                        li {
                            div style="display: flex; justify-content: space-between; align-items: center;" {
                                strong { (name) }
                                @if creator_id == Some(current_user_id) && *id != current_user_id {
                                    form action=(format!("/api/group/{}/member/remove", group_uuid)) method="post" style="display: inline;" {
                                        input type="hidden" name="user_id" value=(id.to_string());
                                        button type="submit" class="btn-delete" { "✕" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn invite_toggle(enabled: bool) -> Markup {
        html! {
            label class="switch" {
                @if enabled {
                    input type="checkbox" name="enabled" checked;
                } @else {
                    input type="checkbox" name="enabled";
                }
                span.slider { }
                " Enable Group Invitations"
            }
        }
    }

    pub fn join_link(full_url: String) -> Markup {
        html! {
            div.join-section {
                label { "Join Link: " }
                input type="text" value=(full_url) readonly style="width: 100%;";
            }
        }
    }

    pub fn join_page(group_name: String, creator_name: String, group_uuid: Uuid) -> Markup {
        html! {
            div.container {
                h1 { "Join Group" }
                p { "You are about to join " strong { (group_name) } "." }
                p { "Created by: " strong { (creator_name) } }
                form action=(format!("/api/group/{}/join", group_uuid)) method="post" {
                    button type="submit" { "Join" }
                }
            }
        }
    }

    pub fn settings_link(group_uuid: Uuid) -> Markup {
        let href = format!("/group/{}/settings", group_uuid);
        html! {
            a href=(href) class="btn" { "Group Settings" }
        }
    }

    pub fn back_link(group_uuid: Uuid) -> Markup {
        let href = format!("/group/{}", group_uuid);
        html! {
            a href=(href) class="btn" { "Back to Group" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, test, web};
    use std::sync::Arc;

    #[actix_web::test]
    async fn test_index_redirects_when_no_cookie() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .service(index),
        )
        .await;

        let req = test::TestRequest::get().uri("/").to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);
    }

    #[actix_web::test]
    async fn test_expense_new_unauthorized() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(crate::auth::AuthManager::new([0u8; 32]));

        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(pool.clone()))
                .app_data(web::Data::new(auth_manager.clone()))
                .service(expense_new),
        )
        .await;

        let group_id = Uuid::new_v4();
        let req = test::TestRequest::get()
            .uri(&format!("/group/{}/expense/new", group_id))
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FOUND);
    }

    #[actix_web::test]
    async fn test_expense_new_not_member() {
        let pool = Arc::new(
            DuckdbConnectionManager::file(":memory:").expect("Failed to create in-memory DB"),
        );
        let auth_manager = Arc::new(crate::auth::AuthManager::new([0u8; 32]));

        {
            let mut conn = pool.connect().expect("Failed to connect to DB");
            let query = include_str!("../migration/00init.sql");
            conn.execute_batch(query).expect("Migration failed");
        }

        let user_id = Uuid::new_v4();
        let group_id = Uuid::new_v4();

        {
            let conn = pool.connect().expect("Failed to connect to DB");
            conn.execute(
                "INSERT INTO users (id, name, reg_number, account_number) VALUES (?, ?, ?, ?)",
                (user_id, "Test User", "123", "456"),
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
                .service(expense_new),
        )
        .await;

        let req = test::TestRequest::get()
            .uri(&format!("/group/{}/expense/new", group_id))
            .cookie(actix_web::cookie::Cookie::new("auth_token", token))
            .to_request();

        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::FORBIDDEN);
    }

    #[actix_web::test]
    async fn test_user_add_ok() {
        let app = test::init_service(App::new().service(user_add)).await;

        let req = test::TestRequest::get().uri("/user/add").to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::OK);
    }
}
