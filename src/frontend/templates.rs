use crate::db::ExpenseWithShares;
use maud::{Markup, html};
use std::collections::HashMap;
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

pub fn profile_edit_link(current_path: &str) -> Markup {
    html! {
        div.top-right-nav {
            a href=(format!("/user/edit?next={}", current_path)) class="btn-profile" title="Edit Profile" { "⚙" }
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

pub fn user_edit_form_with_next(info: crate::db::UserBankInfo, next: String) -> Markup {
    let action = format!("/api/user/update?next={}", next);
    html! {
        div.container {
            h1 { "Edit Your Profile" }
            form action=(action) method="post" {
                label for="name" { "Name" }
                input id="name" name="name" required type="text" value=(info.name);
                label for="reg_number" { "Registration Number" }
                input id="reg_number" name="reg_number" required type="text" value=(info.reg_number);
                label for="account_number" { "Account Number" }
                input id="account_number" name="account_number" required type="text" value=(info.account_number);
                label for="phone_number" { "Mobile Number (Optional)" }
                input id="phone_number" name="phone_number" type="text" value=(info.phone_number.unwrap_or_default());
                button type="submit" { "Update Profile" }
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

pub fn settle_page(debts: &[(String, Uuid, f64)], group_uuid: Uuid) -> Markup {
    let list = if debts.is_empty() {
        html! {
            p { "You don't owe anyone anything! You're all settled up." }
        }
    } else {
        html! {
            h2 { "Who to pay" }
            ul.expense-list {
                @for (name, payee_id, amount) in debts {
                    li.expense-item {
                        div style="display: flex; justify-content: space-between; align-items: center; width: 100%;" {
                            div style="display: flex; flex-direction: column;" {
                                span { strong { (name) } }
                                span style="font-weight: bold; font-size: 0.9rem;" { (format!("{:.2}", amount)) " kr." }
                            }
                            a href=(format!("/group/{}/settle/pay?to={}&amount={:.2}", group_uuid, payee_id, amount)) class="btn" { "Pay" }
                        }
                    }
                }
            }
        }
    };

    html! {
        div.container {
            (list)
            hr;
            div style="text-align: center;" {
                a href=(format!("/group/{}", group_uuid)) class="btn-secondary" { "Back to Group" }
            }
        }
    }
}

pub fn pay_page(group_name: String, receiver: crate::db::UserBankInfo, amount: f64, sender_id: Uuid, receiver_id: Uuid, group_uuid: Uuid) -> Markup {
    html! {
        div.container {
            h1 { "Payment Details" }
            p { "You are paying " strong { (receiver.name) } " for " strong { (group_name) } "." }
            
            div.bank-info {
                p { strong { "Registration Number: " } (receiver.reg_number) }
                p { strong { "Account Number: " } (receiver.account_number) }
                @if let Some(phone) = receiver.phone_number.as_ref().filter(|p| !p.trim().is_empty()) {
                    p { strong { "Phone Number: " } (phone) }
                }
            }

            hr;
            form action=(format!("/api/transaction/create")) method="post" {
                input type="hidden" name="group_id" value=(group_uuid.to_string());
                input type="hidden" name="src_id" value=(sender_id.to_string());
                input type="hidden" name="dst_id" value=(receiver_id.to_string());
                input type="hidden" name="amount" value=(amount.to_string());
                button type="submit" class="btn" { "I have sent the money" }
            }
            
            div style="margin-top: 20px; text-align: center;" {
                a href=(format!("/group/{}", group_uuid)) class="btn-secondary" { "Back to Group" }
            }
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

pub fn unconfirmed_transactions_list(transactions: &[(Uuid, Uuid, f64)], members: &HashMap<Uuid, String>, group_uuid: Uuid) -> Markup {
    if transactions.is_empty() {
        html! { }
    } else {
        html! {
            div.unconfirmed-section {
                h2 { "Pending Payments" }
                ul.expense-list {
                    @for (tx_id, src_id, amount) in transactions {
                        @let sender_name = members.get(&src_id).cloned().unwrap_or_else(|| "Unknown".to_string());
                        li.expense-item {
                            div style="display: flex; justify-content: space-between; align-items: center; width: 100%;" {
                                div {
                                    span { "Payment from " strong { (sender_name) } }
                                    span style="margin-left: 10px; font-weight: bold;" { (format!("{:.2}", amount)) " kr." }
                                }
                                div.expense-actions style="display: flex; gap: 10px;" {
                                    a href=(format!("/api/transaction/confirm/{}", tx_id)) class="btn-confirm" { "✓" }
                                    a href=(format!("/api/transaction/decline/{}", tx_id)) class="btn-delete" { "✕" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
