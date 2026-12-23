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

use crate::calculation_alg::CalState;

mod templates;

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
        .service(user_edit)
        .service(user_update)
        .service(settle)
        .service(pay)
        .service(create_transaction)
        .service(confirm_transaction)
        .service(decline_transaction)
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
            body {
                (templates::profile_edit_link(req.path()))
                (form)
            }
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

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(
                actix_web::cookie::Cookie::build("auth_token", "")
                    .path("/")
                    .max_age(actix_web::cookie::time::Duration::ZERO)
                    .finish(),
            )
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    if !crate::db::is_group_member(&conn, uuid, user_id) {
        return HttpResponse::Forbidden().body("You are not a member of this group");
    }

    let group_name = crate::db::fetch_group_name(&conn, uuid);
    let invite_enabled = crate::db::fetch_invite_status(&conn, uuid);
    let members = crate::db::fetch_group_member_identities(&conn, uuid);
    let expenses = crate::db::fetch_group_expenses(&conn, uuid);
    let shares = crate::db::fetch_group_shares(&conn, uuid);
    let user_state = crate::db::fetch_user_current_state(&conn, uuid, user_id);
    let unconfirmed_txs = crate::db::fetch_unconfirmed_transactions(&conn, uuid, user_id);

    let member_map: HashMap<Uuid, String> = members.iter().cloned().collect();
    let mut shares_map: HashMap<Uuid, Vec<(String, f64)>> = HashMap::new();
    for share in &shares {
        let name = member_map
            .get(&share.user_id)
            .cloned()
            .unwrap_or_else(|| "Unknown".to_string());
        shares_map
            .entry(share.expense_id)
            .or_insert_with(Vec::new)
            .push((name, share.amount_covered));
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
    let unconfirmed_markup =
        templates::unconfirmed_transactions_list(&unconfirmed_txs, &member_map, uuid);
    let expense_list = templates::expense_list(uuid, &expenses_with_shares);

    let domain = req
        .headers()
        .get("Host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost");
    let join_link = templates::join_link(format!("https://{}/group/{}/join", domain, uuid));
    let settings_link = templates::settings_link(uuid);

    let full_markup = html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                (templates::profile_edit_link(req.path()))
                div.container {
                    (user_state_markup)
                    (unconfirmed_markup)
                    (expense_list)
                }
                footer {
                    div.container {
                        @if invite_enabled {
                            (join_link)
                            hr;
                        } @else if user_state < 0.0 {
                            a href=(format!("/group/{}/settle", uuid)) class="btn" { "Settle Expenses" }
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

#[get("/group/{uuid}/settle")]
async fn settle(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> impl Responder {
    let group_id = path.into_inner();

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

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(
                actix_web::cookie::Cookie::build("auth_token", "")
                    .path("/")
                    .max_age(actix_web::cookie::time::Duration::ZERO)
                    .finish(),
            )
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

    if !crate::db::is_group_member(&conn, group_id, user_id) {
        return HttpResponse::Forbidden().body("Not a member");
    }

    let members = crate::db::fetch_group_member_identities(&conn, group_id);

    let mut cal_state = CalState::new();
    let mut member_map = HashMap::new();
    for (id, _) in &members {
        let idx = cal_state.add_person(*id);
        member_map.insert(*id, idx);
    }

    let expenses = crate::db::fetch_group_expenses(&conn, group_id);
    let shares = crate::db::fetch_group_shares(&conn, group_id);
    let transactions = crate::db::fetch_group_transactions(&conn, group_id);

    for exp in &expenses {
        if let Some(&payer_idx) = member_map.get(&exp.user_id_source) {
            for share in shares.iter().filter(|s| s.expense_id == exp.id) {
                if let Some(&share_user_idx) = member_map.get(&share.user_id) {
                    cal_state.add_expense(
                        payer_idx,
                        share_user_idx,
                        (share.amount_covered * 100.0).round() as i32,
                    );
                }
            }
        }
    }

    for (src, dst, amount) in transactions {
        if let (Some(&src_idx), Some(&dst_idx)) = (member_map.get(&src), member_map.get(&dst)) {
            cal_state.add_transaction(src_idx, dst_idx, (amount * 100.0).round() as i32);
        }
    }

    let optimal_trans = crate::calculation_alg::calc_expense(&mut cal_state);

    let mut debts = Vec::new();
    for t in optimal_trans {
        if t.src_uuid == user_id {
            let dst_name = members
                .iter()
                .find(|(id, _)| *id == t.dst_uuid)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "Unknown".to_string());

            debts.push((dst_name, t.dst_uuid, t.amount as f64 / 100.0));
        }
    }

    let group_name = crate::db::fetch_group_name(&conn, group_id);
    let header = templates::header(&format!("Settle Expenses: {}", group_name));
    let settle_page = templates::settle_page(&debts, group_id);

    HttpResponse::Ok().body(html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                (templates::profile_edit_link(req.path()))
                (settle_page)
            }
        }
    })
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

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(
                actix_web::cookie::Cookie::build("auth_token", "")
                    .path("/")
                    .max_age(actix_web::cookie::time::Duration::ZERO)
                    .finish(),
            )
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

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
            body {
                (templates::profile_edit_link(req.path()))
                (page)
            }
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

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(
                actix_web::cookie::Cookie::build("auth_token", "")
                    .path("/")
                    .max_age(actix_web::cookie::time::Duration::ZERO)
                    .finish(),
            )
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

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
                (templates::profile_edit_link(req.path()))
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

    if !crate::db::user_exists(&conn, user_id) {
        return HttpResponse::Found()
            .cookie(
                actix_web::cookie::Cookie::build("auth_token", "")
                    .path("/")
                    .max_age(actix_web::cookie::time::Duration::ZERO)
                    .finish(),
            )
            .insert_header((header::LOCATION, "/user/add"))
            .finish();
    }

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
            body {
                (templates::profile_edit_link(req.path()))
                (form)
            }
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

#[get("/user/edit")]
async fn user_edit(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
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

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    let user_info = match crate::db::fetch_user_bank_info(&conn, user_id) {
        Some(info) => info,
        None => return HttpResponse::NotFound().body("User not found"),
    };

    let next = query
        .get("next")
        .cloned()
        .unwrap_or_else(|| "/".to_string());
    let header = templates::header("Edit Profile");
    let form = templates::user_edit_form_with_next(user_info, next);

    HttpResponse::Ok().body(html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                (templates::profile_edit_link(req.path()))
                (form)
            }
        }
    })
}

#[post("/api/user/update")]
async fn user_update(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
    form: web::Form<std::collections::HashMap<String, String>>,
) -> impl Responder {
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => return HttpResponse::Unauthorized().finish(),
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => return HttpResponse::Unauthorized().finish(),
    };

    let name = form.get("name").cloned().unwrap_or_default();
    let reg_number = form.get("reg_number").cloned().unwrap_or_default();
    let account_number = form.get("account_number").cloned().unwrap_or_default();
    let phone_number = form.get("phone_number").cloned();

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    crate::db::update_user_bank_info(
        &conn,
        user_id,
        crate::db::UserBankInfo {
            name,
            reg_number,
            account_number,
            phone_number,
        },
    );

    let next = query
        .get("next")
        .cloned()
        .unwrap_or_else(|| "/".to_string());

    HttpResponse::Found()
        .insert_header((header::LOCATION, next))
        .finish()
}

#[get("/group/{uuid}/settle/pay")]
async fn pay(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    path: web::Path<Uuid>,
    req: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> impl Responder {
    let group_id = path.into_inner();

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

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    let to_user_id = match query.get("to").and_then(|id| Uuid::parse_str(id).ok()) {
        Some(id) => id,
        None => return HttpResponse::BadRequest().body("Missing or invalid 'to' parameter"),
    };

    let amount: f64 = match query.get("amount").and_then(|a| a.parse().ok()) {
        Some(a) => a,
        None => return HttpResponse::BadRequest().body("Missing or invalid 'amount' parameter"),
    };

    let receiver_info = match crate::db::fetch_user_bank_info(&conn, to_user_id) {
        Some(info) => info,
        None => return HttpResponse::NotFound().body("Receiver not found"),
    };

    let group_name = crate::db::fetch_group_name(&conn, group_id);
    let header = templates::header("Payment Details");
    let page = templates::pay_page(
        group_name,
        receiver_info,
        amount,
        user_id,
        to_user_id,
        group_id,
    );

    HttpResponse::Ok().body(html! {
        (DOCTYPE)
        html {
            head { (header) }
            body {
                (templates::profile_edit_link(req.path()))
                (page)
            }
        }
    })
}

#[post("/api/transaction/create")]
async fn create_transaction(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    req: HttpRequest,
    form: web::Form<std::collections::HashMap<String, String>>,
) -> impl Responder {
    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => return HttpResponse::Unauthorized().finish(),
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => return HttpResponse::Unauthorized().finish(),
    };

    let group_id = match form.get("group_id").and_then(|id| Uuid::parse_str(id).ok()) {
        Some(id) => id,
        None => return HttpResponse::BadRequest().body("Invalid group_id"),
    };

    let dst_id = match form.get("dst_id").and_then(|id| Uuid::parse_str(id).ok()) {
        Some(id) => id,
        None => return HttpResponse::BadRequest().body("Invalid dst_id"),
    };

    let amount: f64 = match form.get("amount").and_then(|a| a.parse().ok()) {
        Some(a) => a,
        None => return HttpResponse::BadRequest().body("Invalid amount"),
    };

    let pool = _db.clone();
    let mut conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    crate::db::add_unconfirmed_payment(&mut conn, group_id, user_id, dst_id, amount);

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{}/settle", group_id)))
        .finish()
}

#[get("/api/transaction/confirm/{id}")]
async fn confirm_transaction(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> impl Responder {
    let transaction_id = path.into_inner();

    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => return HttpResponse::Unauthorized().finish(),
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => return HttpResponse::Unauthorized().finish(),
    };

    let pool = _db.clone();
    let mut conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    // Verify that the user is the destination of this transaction and get group_id
    let transaction_data: Option<(Uuid, Uuid)> = conn
        .query_row(
            "SELECT group_id, user_id_destination FROM transactions WHERE id = ?",
            [transaction_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();

    let (group_id, dst_id) = match transaction_data {
        Some(data) => data,
        None => return HttpResponse::NotFound().body("Transaction not found"),
    };

    if dst_id != user_id {
        return HttpResponse::Forbidden().body("You cannot confirm this transaction");
    }

    crate::db::confirm_transaction(&mut conn, transaction_id);

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{}", group_id)))
        .finish()
}

#[get("/api/transaction/decline/{id}")]
async fn decline_transaction(
    _db: web::Data<Arc<DuckdbConnectionManager>>,
    auth_manager: web::Data<Arc<crate::auth::AuthManager>>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> impl Responder {
    let transaction_id = path.into_inner();

    let auth_token = match req.cookie("auth_token") {
        Some(cookie) => cookie.value().to_string(),
        None => return HttpResponse::Unauthorized().finish(),
    };

    let user_id = match auth_manager.decrypt_uuid(&auth_token) {
        Ok(id) => id,
        Err(_) => return HttpResponse::Unauthorized().finish(),
    };

    let pool = _db.clone();
    let mut conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => return HttpResponse::InternalServerError().body("DB error"),
    };

    // Verify that the user is the destination of this transaction and get group_id
    let transaction_data: Option<(Uuid, Uuid)> = conn
        .query_row(
            "SELECT group_id, user_id_destination FROM transactions WHERE id = ?",
            [transaction_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();

    let (group_id, dst_id) = match transaction_data {
        Some(data) => data,
        None => return HttpResponse::NotFound().body("Transaction not found"),
    };

    if dst_id != user_id {
        return HttpResponse::Forbidden().body("You cannot decline this transaction");
    }

    crate::db::decline_transaction(&mut conn, transaction_id);

    HttpResponse::Found()
        .insert_header((header::LOCATION, format!("/group/{}", group_id)))
        .finish()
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
