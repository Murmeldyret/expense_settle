use uuid::Uuid;
use duckdb::Connection;

#[derive(Debug)]
pub struct ExpenseRecord {
    pub id: Uuid,
    pub description: String,
    pub amount: f64,
    pub source_name: String,
    pub created_at: String,
}

#[derive(Debug)]
pub struct ShareRecord {
    pub expense_id: Uuid,
    pub user_name: String,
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
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?)",
        [group_id, user_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub fn fetch_group_name(conn: &Connection, group_id: Uuid) -> String {
    conn.query_row("SELECT name FROM groups WHERE id = ?", [group_id], |row| {
        row.get(0)
    })
    .unwrap_or_else(|_| "Unknown Group".to_string())
}

pub fn fetch_invite_status(conn: &Connection, group_id: Uuid) -> bool {
    conn.query_row(
        "SELECT enabled FROM group_invitations WHERE group_id = ? ORDER BY created_at DESC LIMIT 1",
        [group_id],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub fn fetch_group_members(conn: &Connection, group_id: Uuid) -> Vec<(Uuid, String, Option<String>, String, String)> {
    let mut stmt = conn
        .prepare("SELECT u.id, u.name, u.phone_number, u.reg_number, u.account_number FROM group_members gm JOIN users u ON gm.user_id = u.id WHERE gm.group_id = $1")
        .unwrap();
    let mut rows = stmt.query([group_id]).unwrap();
    let mut members = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        members.push((
            row.get(0).unwrap(),
            row.get(1).unwrap(),
            row.get(2).unwrap(),
            row.get(3).unwrap(),
            row.get(4).unwrap(),
        ));
    }
    members
}

pub fn fetch_group_expenses(conn: &Connection, group_id: Uuid) -> Vec<ExpenseRecord> {
    let mut stmt = conn
        .prepare("SELECT e.id, e.description, e.amount, u.name AS source_name, strftime(e.created_at, '%Y-%m-%d %H:%M:%S') AS created_at_str FROM expenses e JOIN users u ON e.user_id_source = u.id WHERE e.group_id = $1 ORDER BY e.created_at DESC")
        .unwrap();
    let mut rows = stmt.query([group_id]).unwrap();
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
    expenses
}

pub fn fetch_group_shares(conn: &Connection, group_id: Uuid) -> Vec<ShareRecord> {
    let mut stmt = conn
        .prepare("SELECT es.expense_id, us.name AS user_name, es.amount_covered FROM expense_shares es JOIN users us ON es.user_id = us.id JOIN expenses e ON es.expense_id = e.id WHERE e.group_id = $1")
        .unwrap();
    let mut rows = stmt.query([group_id]).unwrap();
    let mut shares = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        shares.push(ShareRecord {
            expense_id: row.get(0).unwrap(),
            user_name: row.get(1).unwrap(),
            amount_covered: row.get(2).unwrap(),
        });
    }
    shares
}
