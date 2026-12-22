CREATE TABLE IF NOT EXISTS users (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  name TEXT NOT NULL,
  phone_number TEXT DEFAULT NULL,
  reg_number TEXT NOT NULL,
  account_number TEXT NOT NULL,
  last_seen TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS groups (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  name TEXT NOT NULL,
  creator_id UUID REFERENCES users(id),
  last_used TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS group_members (
  group_id UUID REFERENCES groups(id),
  user_id UUID REFERENCES users(id),
  PRIMARY KEY (group_id, user_id)
);

CREATE TABLE IF NOT EXISTS group_invitations (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  group_id UUID NOT NULL REFERENCES groups(id),
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS transactions (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  group_id UUID REFERENCES groups(id),
  user_id_source UUID REFERENCES users(id),
  user_id_destination UUID REFERENCES users(id),
  amount DECIMAL(10, 2) NOT NULL,
  created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS confirmed_transactions (
  transaction_id UUID PRIMARY KEY REFERENCES transactions(id),
  confirmed_at TIMESTAMP NOT NULL DEFAULT NOW()
);

-- NEW: Expenses table - tracks a single expense event in a group
-- The user_id_source identifies who initiated/reported the expense
CREATE TABLE IF NOT EXISTS expenses (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  group_id UUID NOT NULL REFERENCES groups(id),
  user_id_source UUID NOT NULL REFERENCES users(id),
  description TEXT, -- Optional: context of the expense (e.g., "Lunch at Café X")
  amount DECIMAL(10, 2) NOT NULL, -- Total amount of the expense
  created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

-- NEW: Expense shares table - tracks how much each user contributed to a specific expense
-- Implements the one-to-many relation: one expense has many shares (users covering parts of it)
CREATE TABLE IF NOT EXISTS expense_shares (
  id UUID PRIMARY KEY DEFAULT uuidv7(),
  expense_id UUID NOT NULL REFERENCES expenses(id),
  user_id UUID NOT NULL REFERENCES users(id),
  amount_covered DECIMAL(10, 2) NOT NULL, -- How much this user paid toward this expense
  created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

-- Critical constraint: Prevents a user from adding multiple shares for the same expense
-- Enforced by DuckDB's UNIQUE constraint (which auto-creates an ART index for performance)
CREATE UNIQUE INDEX IF NOT EXISTS idx_expense_shares_unique ON expense_shares(expense_id, user_id);

-- Performance index: Speeds up fetching all expenses for a group (common query for /group/{uuid})
CREATE INDEX IF NOT EXISTS idx_expenses_group_id ON expenses(group_id);

-- Optional but recommended: Speeds up queries like "show me all expenses I contributed to"
CREATE INDEX IF NOT EXISTS idx_expense_shares_user_id ON expense_shares(user_id);
