use std::sync::Arc;

use actix_web::{App, HttpServer, web};
use duckdb::Connection;
use r2d2::ManageConnection;

mod calculation_alg;
mod frontend;

mod api;
mod auth;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let mut local_data = dirs::data_local_dir().expect("Fuck");
    local_data.push("expense_settle");

    std::fs::create_dir_all(&local_data).unwrap();

    let db_path = local_data.join("db.db");

    let pool =
        Arc::new(duckdb::DuckdbConnectionManager::file(db_path).expect("Could not open database"));
    let mut conn = pool.connect().unwrap();
    migration(&mut conn);

    let auth_key = [0u8; 32]; // In a real app, load this from an environment variable
    let auth_manager = std::sync::Arc::new(auth::AuthManager::new(auth_key));

    let host = "127.0.0.1";
    let port = 8080;
    println!("Server running at http://localhost:{}", port);

    HttpServer::new(move || {
        let app = App::new()
            .app_data(web::Data::new(pool.clone()))
            .app_data(web::Data::new(auth_manager.clone()))
            .service(frontend::index);
        let app = frontend::setup_endpoints(app);
        let app = api::setup_endpoints(app);

        app
    })
    .bind((host, port))?
    .run()
    .await
}

fn migration(conn: &mut Connection) {
    let tx = conn.transaction().expect("Could not start transaction");
    let query = include_str!("../migration/00init.sql");

    tx.execute_batch(query).expect("Could not run migration");
    tx.commit().expect("Could not commit transaction");
}
