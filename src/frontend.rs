use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use actix_web::{
    App, Error, HttpRequest, HttpResponse, Responder,
    dev::{ServiceFactory, ServiceRequest},
    get, web,
};
use duckdb::DuckdbConnectionManager;
use maud::html;
use r2d2::ManageConnection;
use uuid::Uuid;

#[derive(Debug)]
struct ExpenseRecord {
    id: Uuid,
    description: String,
    amount: f64,
    source_name: String,
    created_at: String,
}

#[derive(Debug)]
struct ShareRecord {
    expense_id: Uuid,
    user_name: String,
    amount_covered: f64,
}

#[derive(Debug)]
struct ExpenseWithShares {
    id: Uuid,
    description: String,
    amount: f64,
    source_name: String,
    created_at: String,
    contributors: Vec<(String, f64)>,
}

pub fn setup_endpoints<T>(app: App<T>) -> App<T>
where
    T: ServiceFactory<ServiceRequest, Config = (), Error = Error, InitError = ()>,
{
    app.service(index).service(style).service(group)
}

#[get("/")]
async fn index(_db: web::Data<Arc<DuckdbConnectionManager>>) -> impl Responder {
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
async fn group(_db: web::Data<Arc<DuckdbConnectionManager>>, req: HttpRequest) -> impl Responder {
    let uuid: Uuid = req.match_info().get("uuid").unwrap().parse().unwrap();

    let pool = _db.clone();
    let conn = match pool.connect() {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::InternalServerError()
                .body("Failed to connect to database for group page");
        }
    };

    let mut stmt = conn.prepare("SELECT e.id, e.description, e.amount, u.name AS source_name, TO_CHAR(e.created_at, 'YYYY-MM-DD HH24:MI:SS') AS created_at_str FROM expenses e JOIN users u ON e.user_id_source = u.id WHERE e.group_id = $1 ORDER BY e.created_at DESC").unwrap();
    let mut rows = stmt.query([uuid]).unwrap();
    let mut expenses = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        expenses.push(ExpenseRecord {
            id: row.get(0).unwrap(),
            description: row.get(1).unwrap(),
            amount: row.get(2).unwrap(),
            source_name: row.get(3).unwrap(),
            created_at: row.get(4).unwrap(),
        });
    }

    let mut stmt_shares = conn.prepare("SELECT es.expense_id, us.name AS user_name, es.amount_covered FROM expense_shares es JOIN users us ON es.user_id = us.id JOIN expenses e ON es.expense_id = e.id WHERE e.group_id = $1").unwrap();
    let mut rows_shares = stmt_shares.query([uuid]).unwrap();
    let mut shares = Vec::new();
    while let Some(row) = rows_shares.next().unwrap() {
        shares.push(ShareRecord {
            expense_id: row.get(0).unwrap(),
            user_name: row.get(1).unwrap(),
            amount_covered: row.get(2).unwrap(),
        });
    }

    let mut shares_map: HashMap<Uuid, Vec<(String, f64)>> = HashMap::new();
    for share in &shares {
        shares_map
            .entry(share.expense_id)
            .or_insert_with(Vec::new)
            .push((share.user_name.clone(), share.amount_covered));
    }

    let expenses_with_shares: Vec<ExpenseWithShares> = expenses
        .into_iter()
        .map(|e| ExpenseWithShares {
            id: e.id,
            description: e.description,
            amount: e.amount,
            source_name: e.source_name,
            created_at: e.created_at,
            contributors: shares_map.remove(&e.id).unwrap_or_default(),
        })
        .collect();

    let header = templates::header(&format!("Group: {}", uuid));
    let expense_list = templates::expense_list(uuid, &expenses_with_shares);
    let full_markup = html! {
        ( header )
        body { (expense_list) }
    };

    HttpResponse::Ok().body(full_markup)
}

mod templates {
    use maud::{DOCTYPE, Markup, html};
    use uuid::Uuid;
    use super::ExpenseWithShares;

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
                hr
                a href=(add_expense_href) class="btn" { "Add New Expense" }
            }
        }
    }

    pub fn list_group_members(group_members: impl Iterator<Item = (String, Uuid)>) -> Markup {
        html! { @for mem in group_members {
            p { (mem.0) }
        }}
    }
}
