use duckdb::Connection;
use duckdb::DuckdbConnectionManager;
use once_cell::sync::OnceCell;
use r2d2::ManageConnection;
use std::sync::Arc;
use uuid::Uuid;

pub static DB_POOL: OnceCell<Arc<DuckdbConnectionManager>> = OnceCell::new();

pub fn init_db_pool(pool: Arc<DuckdbConnectionManager>) {
    let _ = DB_POOL.set(pool);
}

#[derive(Debug, Clone)]
pub struct ExpenseRecord {
    pub id: Uuid,
    pub description: String,
    pub amount: f64,
    pub user_id_source: Uuid,
    pub source_name: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ShareRecord {
    pub expense_id: Uuid,
    pub user_id: Uuid,
    pub amount_covered: f64,
}

#[derive(Debug)]
pub struct ExpenseWithShares {
    pub id: Uuid,
    pub description: String,
    pub amount: f64,
    pub source_name: String,
    pub created_at: String,
    pub contributors: Vec<(String, f64)>,
}

pub fn is_group_member(conn: &Connection, group_id: Uuid, user_id: Uuid) -> bool {
    log::debug!("Checking if user {} is member of group {}", user_id, group_id);
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?)",
        [group_id, user_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub fn create_group(conn: &Connection, name: String, creator_id: Uuid) -> Uuid {
    log::debug!("Creating group '{}' by user {}", name, creator_id);
    conn.query_row(
        "INSERT INTO groups (name, creator_id) VALUES (?, ?) RETURNING id;",
        (name, creator_id),
        |row| row.get(0),
    )
    .expect("Failed to create group")
}

pub fn add_member(conn: &Connection, group_id: Uuid, user_id: Uuid) {
    log::debug!("Adding member {} to group {}", user_id, group_id);
    conn.execute(
        "INSERT INTO group_members (group_id, user_id) VALUES (?, ?)",
        (group_id, user_id),
    )
    .expect("Failed to add member to group");
}

pub fn create_user(
    conn: &Connection,
    name: String,
    reg_number: String,
    account_number: String,
    phone_number: Option<String>,
) -> Uuid {
    log::debug!("Creating user: {}", name);
    conn.query_row(
        "INSERT INTO users (name, reg_number, account_number, phone_number) VALUES (?, ?, ?, ?) RETURNING id;",
        (name, reg_number, account_number, phone_number),
        |row| row.get(0),
    )
    .expect("Failed to create user")
}

pub fn fetch_user_name(conn: &Connection, user_id: Uuid) -> Option<String> {
    log::debug!("Fetching name for user {}", user_id);
    conn.query_row("SELECT name FROM users WHERE id = ?", [user_id], |row| {
        row.get(0)
    })
    .ok()
    .flatten()
}

pub fn fetch_group_name(conn: &Connection, group_id: Uuid) -> String {
    log::debug!("Fetching name for group {}", group_id);
    conn.query_row("SELECT name FROM groups WHERE id = ?", [group_id], |row| {
        row.get(0)
    })
    .unwrap_or_else(|_| "Unknown Group".to_string())
}

pub fn fetch_group_creator(conn: &Connection, group_id: Uuid) -> Option<Uuid> {
    log::debug!("Fetching creator for group {}", group_id);
    conn.query_row(
        "SELECT creator_id FROM groups WHERE id = ?",
        [group_id],
        |row| row.get(0),
    )
    .ok()
    .flatten()
}

pub fn fetch_invite_status(conn: &Connection, group_id: Uuid) -> bool {
    log::debug!("Fetching invite status for group {}", group_id);
    conn.query_row(
        "SELECT enabled FROM group_invitations WHERE group_id = ? ORDER BY id DESC LIMIT 1",
        [group_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub fn update_invite_status(conn: &Connection, group_id: Uuid, enabled: bool) {
    log::debug!("Updating invite status for group {}: {}", group_id, enabled);
    conn.execute(
        "INSERT INTO group_invitations (group_id, enabled) VALUES (?, ?)",
        (group_id, enabled),
    )
    .expect("Failed to update invite status");
}

pub fn join_group(conn: &Connection, group_id: Uuid, user_id: Uuid) {
    log::debug!("User {} joining group {}", user_id, group_id);
    conn.execute(
        "INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?, ?)",
        [group_id, user_id],
    )
    .expect("Failed to join group");
}

pub fn create_expense(
    conn: &Connection,
    group_id: Uuid,
    user_id: Uuid,
    description: Option<String>,
    amount: f64,
) -> Uuid {
    log::debug!("Creating expense in group {} by user {}: {:?}, amount {}", group_id, user_id, description, amount);
    conn.query_row(
        "INSERT INTO expenses (group_id, user_id_source, description, amount) VALUES (?, ?, ?, ?) RETURNING id;",
        (group_id, user_id, description, amount),
        |row| row.get(0),
    )
    .expect("Failed to create expense")
}

pub fn fetch_group_member_ids(conn: &Connection, group_id: Uuid) -> Vec<Uuid> {
    log::debug!("Fetching member IDs for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT user_id FROM group_members WHERE group_id = ?")
        .expect("Failed to prepare member ids query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute member ids query");
    let mut ids = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next member id row") {
        ids.push(row.get(0).expect("Failed to get member id"));
    }
    ids
}

pub fn add_expense_share(conn: &Connection, expense_id: Uuid, user_id: Uuid, amount: f64) {
    log::debug!("Adding expense share: expense {}, user {}, amount {}", expense_id, user_id, amount);
    conn.execute(
        "INSERT INTO expense_shares (expense_id, user_id, amount_covered) VALUES (?, ?, ?)",
        (expense_id, user_id, amount),
    )
    .expect("Failed to add expense share");
}

pub fn fetch_group_member_names(conn: &Connection, group_id: Uuid) -> Vec<String> {
    log::debug!("Fetching member names for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT u.name FROM group_members gm JOIN users u ON gm.user_id = u.id WHERE gm.group_id = $1 ORDER BY u.name ASC")
        .expect("Failed to prepare member names query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute member names query");
    let mut names = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next member row") {
        names.push(row.get(0).expect("Failed to get member name"));
    }
    names
}

pub fn fetch_group_member_identities(conn: &Connection, group_id: Uuid) -> Vec<(Uuid, String)> {
    log::debug!("Fetching member identities for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT u.id, u.name FROM group_members gm JOIN users u ON gm.user_id = u.id WHERE gm.group_id = $1 ORDER BY u.name ASC")
        .expect("Failed to prepare member identities query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute member identities query");
    let mut members = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next member identity row") {
        members.push((
            row.get(0).expect("Failed to get member id"),
            row.get(1).expect("Failed to get member name"),
        ));
    }
    members
}

pub fn remove_group_member(
    conn: &Connection,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<(), duckdb::Error> {
    log::debug!("Removing member {} from group {}", user_id, group_id);
    conn.execute(
        "DELETE FROM group_members WHERE group_id = ? AND user_id = ?",
        (group_id, user_id),
    )
    .map(|_| ())
}

pub fn delete_expense(conn: &mut Connection, expense_id: Uuid) -> Result<(), duckdb::Error> {
    log::debug!("Deleting expense {}", expense_id);
    conn.execute(
        "DELETE FROM expense_shares WHERE expense_id = ?",
        [expense_id],
    )?;
    conn.execute("DELETE FROM expenses WHERE id = ?", [expense_id])?;
    Ok(())
}

pub fn close_group(conn: &mut Connection, group_id: Uuid) -> Result<(), duckdb::Error> {
    log::debug!("Closing group {}", group_id);
    let tx = conn.transaction().map_err(|e| e)?;

    tx.execute("DELETE FROM expense_shares WHERE expense_id IN (SELECT id FROM expenses WHERE group_id = ?)", [group_id])?;
    tx.execute("DELETE FROM expenses WHERE group_id = ?", [group_id])?;
    tx.execute("DELETE FROM group_members WHERE group_id = ?", [group_id])?;
    tx.execute(
        "DELETE FROM group_invitations WHERE group_id = ?",
        [group_id],
    )?;
    tx.execute("DELETE FROM transactions WHERE group_id = ?", [group_id])?;
    tx.execute("DELETE FROM groups WHERE id = ?", [group_id])?;

    tx.commit().map_err(|e| e)
}

pub fn fetch_group_expenses(conn: &Connection, group_id: Uuid) -> Vec<ExpenseRecord> {
    log::debug!("Fetching expenses for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT e.id, e.description, e.amount, e.user_id_source, u.name AS source_name, strftime(e.created_at, '%Y-%m-%d %H:%M:%S') AS created_at_str FROM expenses e JOIN users u ON e.user_id_source = u.id WHERE e.group_id = $1 ORDER BY e.created_at DESC")
        .expect("Failed to prepare expenses query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute expenses query");
    let mut expenses = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next expense row") {
        expenses.push(ExpenseRecord {
            id: row.get(0).expect("Failed to get expense id"),
            description: row.get(1).expect("Failed to get expense description"),
            amount: row.get(2).expect("Failed to get expense amount"),
            user_id_source: row.get(3).expect("Failed to get expense user_id_source"),
            source_name: row.get(4).expect("Failed to get expense source name"),
            created_at: row.get(5).expect("Failed to get expense created_at"),
        });
    }
    expenses
}

pub fn fetch_group_shares(conn: &Connection, group_id: Uuid) -> Vec<ShareRecord> {
    log::debug!("Fetching shares for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT es.expense_id, es.user_id, es.amount_covered FROM expense_shares es JOIN expenses e ON es.expense_id = e.id WHERE e.group_id = $1")
        .expect("Failed to prepare shares query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute shares query");
    let mut shares = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next share row") {
        shares.push(ShareRecord {
            expense_id: row.get(0).expect("Failed to get share expense_id"),
            user_id: row.get(1).expect("Failed to get share user_id"),
            amount_covered: row.get(2).expect("Failed to get share amount_covered"),
        });
    }
    shares
}

pub fn fetch_group_transactions(conn: &Connection, group_id: Uuid) -> Vec<(Uuid, Uuid, f64)> {
    log::debug!("Fetching transactions for group {}", group_id);
    let mut stmt = conn
        .prepare("SELECT user_id_source, user_id_destination, amount FROM transactions WHERE group_id = ?")
        .expect("Failed to prepare transactions query");
    let mut rows = stmt
        .query([group_id])
        .expect("Failed to execute transactions query");
    let mut transactions = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next transaction row") {
        transactions.push((
            row.get(0).expect("Failed to get source id"),
            row.get(1).expect("Failed to get destination id"),
            row.get(2).expect("Failed to get amount"),
        ));
    }
    transactions
}

pub fn fetch_user_current_state(conn: &Connection, group_id: Uuid, user_id: Uuid) -> f64 {
    log::debug!("Fetching current state for user {} in group {}", user_id, group_id);
    conn.query_row(
        "SELECT 
            COALESCE((SELECT SUM(es.amount_covered) FROM expenses e LEFT JOIN expense_shares es ON e.id = es.expense_id WHERE e.group_id = ? AND e.user_id_source = ? AND e.user_id_source != es.user_id), 0.0) + 
            COALESCE((SELECT SUM(amount) FROM transactions WHERE user_id_source = ? AND group_id = ?), 0.0) - 
            COALESCE((SELECT SUM(es.amount_covered) 
                      FROM expense_shares es 
                      JOIN expenses e ON es.expense_id = e.id 
                      WHERE e.group_id = ? AND es.user_id = ? AND e.user_id_source != ?), 0.0) -
            COALESCE((SELECT SUM(t.amount) FROM transactions t JOIN confirmed_transactions ct ON t.id = ct.transaction_id WHERE t.group_id = ? AND t.user_id_destination = ?), 0.0)",
        [group_id, user_id, user_id, group_id, group_id, user_id, user_id, group_id, user_id],
        |row| row.get(0),
    )
    .unwrap_or(0.0)
}

#[derive(Debug, Clone)]
pub struct UserBankInfo {
    pub name: String,
    pub reg_number: String,
    pub account_number: String,
    pub phone_number: Option<String>,
}

pub fn fetch_user_bank_info(conn: &Connection, user_id: Uuid) -> Option<UserBankInfo> {
    log::debug!("Fetching bank info for user {}", user_id);
    conn.query_row(
        "SELECT name, reg_number, account_number, phone_number FROM users WHERE id = ?",
        [user_id],
        |row| {
            Ok(UserBankInfo {
                name: row.get(0)?,
                reg_number: row.get(1)?,
                account_number: row.get(2)?,
                phone_number: row.get(3)?,
            })
        },
    )
    .ok()
}

pub fn add_unconfirmed_payment(conn: &mut Connection, group_id: Uuid, src_id: Uuid, dst_id: Uuid, amount: f64) {
    log::debug!("Adding unconfirmed payment from {} to {} in group {}: {}", src_id, dst_id, group_id, amount);
    let tx = conn.transaction().expect("Failed to start transaction");

    let _transaction_id: Uuid = tx.query_row(
        "INSERT INTO transactions (group_id, user_id_source, user_id_destination, amount) VALUES (?, ?, ?, ?) RETURNING id",
        (group_id, src_id, dst_id, amount),
        |row| row.get(0),
    ).expect("Failed to create transaction");

    tx.commit().expect("Failed to commit payment");
}

pub fn confirm_transaction(conn: &mut Connection, transaction_id: Uuid) {
    log::debug!("Confirming transaction {}", transaction_id);
    conn.execute(
        "INSERT INTO confirmed_transactions (transaction_id) VALUES (?)",
        [transaction_id],
    ).expect("Failed to confirm transaction");
}

pub fn decline_transaction(conn: &mut Connection, transaction_id: Uuid) {
    log::debug!("Declining transaction {}", transaction_id);
    conn.execute("DELETE FROM transactions WHERE id = ?", [transaction_id])
        .expect("Failed to decline transaction");
}

pub fn fetch_unconfirmed_transactions(conn: &Connection, group_id: Uuid, user_id: Uuid) -> Vec<(Uuid, Uuid, f64)> {
    log::debug!("Fetching unconfirmed transactions for user {} in group {}", user_id, group_id);
    let mut stmt = conn
        .prepare("SELECT t.id, t.user_id_source, t.amount FROM transactions t WHERE t.group_id = ? AND t.user_id_destination = ? AND t.id NOT IN (SELECT transaction_id FROM confirmed_transactions)")
        .expect("Failed to prepare unconfirmed transactions query");
    let mut rows = stmt
        .query([group_id, user_id])
        .expect("Failed to execute unconfirmed transactions query");
    let mut transactions = Vec::new();
    while let Some(row) = rows.next().expect("Failed to get next transaction row") {
        transactions.push((
            row.get(0).expect("Failed to get transaction id"),
            row.get(1).expect("Failed to get source id"),
            row.get(2).expect("Failed to get amount"),
        ));
    }
    transactions
}

pub fn update_user_bank_info(
    conn: &Connection,
    user_id: Uuid,
    info: UserBankInfo,
) {
    log::debug!("Updating bank info for user {}", user_id);
    conn.execute(
        "UPDATE users SET name = ?, reg_number = ?, account_number = ?, phone_number = ? WHERE id = ?",
        (info.name, info.reg_number, info.account_number, info.phone_number, user_id),
    )
    .expect("Failed to update user bank info");
}

pub fn user_exists(conn: &Connection, user_id: Uuid) -> bool {
    log::debug!("Checking if user {} exists", user_id);
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?)",
        [user_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}
