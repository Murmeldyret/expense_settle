use duckdb::Connection;

#[test]
fn test_migration_runs() {
    // Use an in-memory database for testing
    let conn = Connection::open_in_memory().expect("Failed to open in-memory database");
    
    let migration_sql = include_str!("../migration/00init.sql");
    
    conn.execute_batch(migration_sql).expect("Migration script failed to execute");
    
    // Verify tables exist by querying the information_schema
    let table_count: i32 = conn.query_row(
        "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'main'", 
        [], 
        |row| row.get(0)
    ).expect("Failed to count tables");
    
    // Tables: groups, users, group_members, transactions, expenses, expense_shares
    assert!(table_count >= 6, "Expected at least 6 tables to be created, found {}", table_count);
}

#[test]
fn test_database_integrity() {
    let conn = Connection::open_in_memory().expect("Failed to open in-memory database");
    let migration_sql = include_str!("../migration/00init.sql");
    conn.execute_batch(migration_sql).expect("Migration script failed to execute");
    
    // 1. Test creating a group
    conn.execute("INSERT INTO groups (name) VALUES ('Test Group')", []).expect("Failed to insert group");
    let group_id: String = conn.query_row("SELECT id FROM groups LIMIT 1", [], |row| row.get(0)).expect("Failed to get group id");

    // 2. Test creating a user
    conn.execute("INSERT INTO users (name, reg_number, account_number) VALUES ('Test User', '123', '456')", []).expect("Failed to insert user");
    let user_id: String = conn.query_row("SELECT id FROM users LIMIT 1", [], |row| row.get(0)).expect("Failed to get user id");
    
    // 3. Test adding a member to a group
    conn.execute("INSERT INTO group_members (group_id, user_id) VALUES (?, ?)", [group_id.clone(), user_id.clone()]).expect("Failed to insert group member");

    // 4. Test creating an expense
    conn.execute("INSERT INTO expenses (group_id, user_id_source, amount, description) VALUES (?, ?, 100.0, 'Test Expense')", [group_id.clone(), user_id.clone()]).expect("Failed to insert expense");
    let expense_id: String = conn.query_row("SELECT id FROM expenses LIMIT 1", [], |row| row.get(0)).expect("Failed to get expense id");

    // 5. Test adding a share to an expense
    conn.execute("INSERT INTO expense_shares (expense_id, user_id, amount_covered) VALUES (?, ?, 100.0)", [expense_id, user_id.clone()]).expect("Failed to insert expense share");
    
    // 6. Test a transaction
    // Create another user
    conn.execute("INSERT INTO users (name, reg_number, account_number) VALUES ('User 2', '789', '012')", []).expect("Failed to insert user 2");
    let user_id_2: String = conn.query_row("SELECT id FROM users WHERE name = 'User 2'", [], |row| row.get(0)).expect("Failed to get user 2 id");
    
    conn.execute("INSERT INTO transactions (group_id, user_id_source, user_id_destination, amount) VALUES (?, ?, ?, 50.0)", [group_id, user_id, user_id_2]).expect("Failed to insert transaction");
}
