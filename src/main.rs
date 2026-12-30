use std::sync::Arc;
use std::env;
use sha2::{Sha256, Digest};

use actix_web::{App, HttpServer, web};
use duckdb::Connection;
use r2d2::ManageConnection;
use dotenvy::dotenv;

mod calculation_alg;
mod frontend;
mod db;

mod api;
mod auth;
mod middleware;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    dotenv().ok();
    env_logger::init();
    log::info!("Starting application...");

    let db_path = get_db_path();

    let pool =
        Arc::new(duckdb::DuckdbConnectionManager::file(db_path).expect("Could not open database"));
    crate::db::init_db_pool(pool.clone());
    let mut conn = pool.connect().expect("Failed to connect to database");
    migration(&mut conn);

    let auth_key_str = env::var("AUTH_SECRET").expect("AUTH_SECRET environment variable must be set");
    let mut hasher = Sha256::new();
    hasher.update(auth_key_str.as_bytes());
    let hash_result = hasher.finalize();
    let mut auth_key = [0u8; 32];
    auth_key.copy_from_slice(&hash_result);

    let auth_manager = std::sync::Arc::new(auth::AuthManager::new(auth_key));

    let host = env::var("APP_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = env::var("APP_PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse::<u16>()
        .expect("APP_PORT must be a valid port number");
    println!("Server running at http://{}:{}", host, port);

    HttpServer::new(move || {
        let app = App::new()
            .app_data(web::Data::new(pool.clone()))
            .app_data(web::Data::new(auth_manager.clone()))
            .wrap(middleware::AuthRefresh);
        let app = frontend::setup_endpoints(app);
        let app = api::setup_endpoints(app);

        app
    })
    .bind((host, port))?
    .run()
    .await
}

fn get_db_path() -> std::path::PathBuf {
    if let Ok(env_path) = env::var("DATABASE_PATH") {
        let path = std::path::PathBuf::from(env_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("Failed to create database directory");
        }
        path
    } else {
        let mut local_data = dirs::data_local_dir().expect("Could not find local data directory");
        local_data.push("expense_settle");
        std::fs::create_dir_all(&local_data).expect("Failed to create local data directory");
        local_data.join("db.db")
    }
}

fn migration(conn: &mut Connection) {
    let tx = conn.transaction().expect("Could not start transaction");
    let query = include_str!("../migration/00init.sql");

    tx.execute_batch(query).expect("Could not run migration");
    tx.commit().expect("Could not commit transaction");
}
