use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use actix_web::{
    App, Error, HttpRequest, HttpResponse, Responder,
    dev::{ServiceFactory, ServiceRequest},
    get,
    http::header,
    web,
};
use duckdb::DuckdbConnectionManager;
use maud::html;
use r2d2::ManageConnection;
use uuid::Uuid;

pub fn setup_endpoints<T>(app: App<T>) -> App<T>
where
    T: ServiceFactory<ServiceRequest, Config = (), Error = Error, InitError = ()>,
{
    app.service(index)
        .service(style)
        .service(group)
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
        ( header )
        body {(form)}
    };
    HttpResponse::Ok().body(full_markup)
}

#[get("/style.css")]
async fn style() -> impl Responder {
    let path: PathBuf = "public/style.css".parse().unwrap();
    let content = fs::read_to_string(path).unwrap();
    HttpResponse::Ok().body(content)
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

    let uuid: Uuid = req.match_info().get("uuid").unwrap().parse().unwrap();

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
    let members = crate::db::fetch_group_members(&conn, uuid);
    let expenses = crate::db::fetch_group_expenses(&conn, uuid);
    let shares = crate::db::fetch_group_shares(&conn, uuid);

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
    let member_list = templates::member_list(&members, invite_enabled);
    let expense_list = templates::expense_list(uuid, &expenses_with_shares);
    let invite_toggle = templates::invite_toggle(uuid, invite_enabled);
    let join_link = if invite_enabled {
        let domain = req
            .headers()
            .get("Host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("localhost");
        let full_url = format!("http://{}/api/group/{}/join", domain, uuid);
        templates::join_link(full_url)
    } else {
        html! {}
    };

    let full_markup = html! {
        ( header )
        body {
            div.container {
                (member_list)
                hr;
                (expense_list)
            }
            footer {
                div.container {
                    (join_link)
                    (invite_toggle)
                }
            }
        }
    };

    HttpResponse::Ok().body(full_markup)
}

#[get("/user/add")]
async fn user_add() -> impl Responder {
    let header = templates::header("Create User");
    let form = templates::user_add_form();
    let full_markup = html! {
        ( header )
        body { (form) }
    };
    HttpResponse::Ok().body(full_markup)
}

mod templates {
    use crate::db::ExpenseWithShares;
    use maud::{DOCTYPE, Markup, html};
    use uuid::Uuid;

    pub fn header(title: &str) -> Markup {
        html! {
            (DOCTYPE)
            meta charset="UTF-8";
            meta name="viewport" content="width=device-width, initial-scale=1.0";
            title { (title) }
            link rel="stylesheet" type="text/css" href="/style.css";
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

    pub fn user_add_form() -> Markup {
        html! {
            div.container {
                h1 { "Create Your User" }
                form action="/api/user/create" method="post" {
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
                            span.user { "User: " (e.source_name) }
                            span.description { "Description: " (e.description) }
                            span.amount { "Amount: " (format!("{:.2}", e.amount)) " €" }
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
        members: &[(Uuid, String, Option<String>, String, String)],
        invite_enabled: bool,
    ) -> Markup {
        html! {
            div.members-section {
                h2 { "Group Members" }
                ul {
                    @for m in members {
                        li {
                            strong { (m.1) }
                            @if !invite_enabled {
                                span { " - Phone: " (m.2.as_deref().unwrap_or("N/A")) }
                                span { " - Reg: " (m.3) }
                                span { " - Acc: " (m.4) }
                            } @else {
                                span { " (Personal info hidden)" }
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn invite_toggle(group_uuid: Uuid, enabled: bool) -> Markup {
        let action = format!("/api/group/{}/toggle-invites", group_uuid);
        html! {
            div.invite-toggle {
                form action=(action) method="post" {
                    label class="switch" {
                        @if enabled {
                            input type="checkbox" name="enabled" checked onchange="this.form.submit()";
                        } @else {
                            input type="checkbox" name="enabled" onchange="this.form.submit()";
                        }
                        span.slider { }
                        " Enable Group Invitations"
                    }
                }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, test, web};
    use std::sync::Arc;

    #[actix_web::test]
    async fn test_index_redirects_when_no_cookie() {
        let pool = Arc::new(DuckdbConnectionManager::file(":memory:").unwrap());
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
    async fn test_user_add_ok() {
        let app = test::init_service(App::new().service(user_add)).await;

        let req = test::TestRequest::get().uri("/user/add").to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), actix_web::http::StatusCode::OK);
    }
}
