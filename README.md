# 🦀 SQL-Rusty

![CI](https://github.com/juancastingo/sql-rusty/actions/workflows/ci.yml/badge.svg)
[![Latest Release](https://img.shields.io/badge/download-latest%20release-2ea44f?logo=github)](https://github.com/juancastingo/sql-rusty/releases/tag/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE-MIT)

A modern, fast, **100% native Rust** multi-database desktop SQL client (**MySQL, MariaDB, PostgreSQL, and SQLite**) for Linux (Ubuntu X11/Wayland), Windows, and macOS, featuring **schema-aware AI inline autocomplete** and **multi-provider AI / CLI Copilot integration** (`Ollama`, `OpenAI/Compatible`, `Anthropic`, `Gemini`, and local CLI tools like `agy` or `llm`).

---

## 📸 Screenshots

<!-- TODO screenshot: docs/images/dashboard.png (Connections Dashboard with Sandbox Demo) -->
<!-- TODO screenshot: docs/images/editor-results.png (SQL Editor + Results Grid) -->
<!-- TODO screenshot: docs/images/explain-tree.png (Visual EXPLAIN Plan Tree & Index Advisor) -->
<!-- TODO screenshot: docs/images/ai-panel.png (Dockable AI SQL Copilot Panel) -->

---

## ✨ Features Implemented in the Base Foundation

- **100% Native Rust Desktop GUI (`eframe` / `egui` + `glow` OpenGL):** Zero WebView overhead, instant startup, low memory footprint, and dark-mode SQL workbench layout.
- **Connection Manager & Built-in Sandbox Mode:**
  - Connect to any MySQL 8.0+ or MariaDB server with SSL/TLS (`Preferred`, `Required`, `Disabled`) and native SSH port forwarding (`ssh -N -L`).
  - Includes an instant **⚡ Sandbox Demo (`ecommerce_prod`)** connection profile preloaded with `users`, `products`, `orders`, `order_items`, and `payments` so you can test every feature immediately without a local MySQL server.
- **Schema Explorer & ER Overview:**
  - Live introspection of databases, tables, approximate row counts, columns, primary keys (`🔑`), foreign keys (`🔗`), and indexes via `INFORMATION_SCHEMA`.
  - Quick actions (`SELECT *`, `DDL`, `Insert Name`) and an Entity-Relationship (ER) schema diagram tab.
  - **Favorite / Pinned Tables (`★` / `☆`):** Pin frequently used tables to the top of the Schema Explorer per connection profile.
- **Multi-Tab SQL Editor with 2-Tier Autocomplete:**
  - Custom SQL lexer and syntax highlighter (keywords, functions, types, strings, numbers, comments).
  - **Tier 1 (<1 ms):** Local schema-aware suggestions for tables, `alias.column` completions, Foreign Key `JOIN ... ON` clauses, and SQL keywords.
  - **Tier 2 (AI Ghost Text):** 3 selectable engines in AI Settings:
    - ⚡ **Option 1: Local Schema Native (0ms, 100% Offline):** Instant schema-driven SQL predictions for `SELECT`, `JOIN`, `WHERE`, `ORDER BY`, `INSERT`, `UPDATE` with zero latency.
    - 🦙 **Option 2: Ollama FIM (~100ms):** Ultra-fast local Fill-In-The-Middle inference using `qwen2.5-coder:1.5b`.
    - 🤖 **Option 3: GitHub Copilot:** Native Device Code OAuth flow to connect your official GitHub Copilot subscription.
  - **Quick SQL Macros (`Tab`):** Expand short abbreviations (`sel*`, `selw`, `cnt*`, `join*`, `ins*`, `upd*`, `del*`, `grp*`) directly in the editor.
  - **Parameterized Queries (`:param_name`):** Automatic dynamic parameter bar with safe value substitution before execution.
  - **Persistent Scratchpad Tabs:** Auto-saves open query tabs every 5 seconds and restores them on startup.
  - **Global Command Palette (`Ctrl+K` / `Ctrl+P`):** Instant fuzzy search across tables, saved snippets, and workbench actions.
  - **Professional SQL Formatter (`Ctrl+Shift+F`):** Built-in beautifier (`sqlformat`) that cleans clauses, indentations, and standardizes keyword casing.
  - **Visual Transaction Controls:** Manual transaction mode with `[Begin Tx]`, `[Commit]`, `[Rollback]` buttons, and uncommitted mutation tracking.
- **Interactive Results Grid & 1-Click Data Visualization:**
  - Virtualized multi-column table with column sorting, client-side pagination (25, 50, 100, 250, 500, All), and execution metrics.
  - **Multi-Results Sub-Tabs:** Executing multi-statement SQL scripts renders each result set in its own sub-tab (`Result 1`, `Result 2`, ...).
  - **Developer Copy Formats:** Right-click any column header to copy values as `SQL IN (...)` or `JS/TS Array`.
  - **FK "Browse Related Rows":** Right-click any cell with an outgoing or incoming foreign key relationship to jump directly to the related rows in a new tab.
  - **No-Code Visual Filter Bar:** Instant multi-operator column filtering (`contains`, `=`, `!=`, `starts with`, `>`, `<`, `IS NULL`, `IS NOT NULL`).
  - **Cell Value & JSON Inspector (`🔍`):** Modal inspector with pretty-printed JSON detection, character/byte counters, and copy-to-clipboard.
  - **Inline Cell Editing:** Double-click any cell on a single-table query with a Primary Key to edit values inline and commit parameterized `UPDATE` statements.
  - **1-Click Interactive Charts (`egui_plot`):** Switch instantly between `📋 Table` and `📊 Chart` (Bar and Line charts) with configurable X/Y axis dropdowns.
  - **AI Insights:** One-click `🤖 AI Insights` button to analyze query results and extract key trends, statistics, and anomalies.
  - **One-Click Exports & CSV Import Wizard:** Export results to **CSV**, **JSON**, **Markdown Table**, or **SQL `INSERT`** statements, or import CSV files with column mapping into existing or new tables.
- **Production Guard & Safe Mode (Security):**
  - **Environment Badging:** Tag connections as `Dev` (green), `Staging` (yellow), or `Production` (red).
  - **Read-Only Mode:** Lock any profile to block all mutation queries (`INSERT`, `UPDATE`, `DELETE`, `DROP`, `ALTER`, `TRUNCATE`).
  - **Destructive Query Confirmation Modal:** Intercepts unconstrained `UPDATE` / `DELETE` (without `WHERE`), `DROP`, or `TRUNCATE` before execution.
- **Visual EXPLAIN Plan Tree & Index Advisor:**
  - Color-coded graphical breakdown of execution steps (`ALL` in red, `range` in yellow, `ref/const` in green).
  - **Smart Index Advisor:** Automatically detects full table scans (`ALL`) and filesort bottlenecks, generating recommended `CREATE INDEX` statements with 1-click Copy and Open in Tab.
- **Schema Diff & Synchronization:**
  - Visual comparison between any two databases (e.g. `dev` vs `prod`).
  - Generates executable `ALTER TABLE` and `CREATE TABLE` migration DDL scripts as well as structured Up/Down versioned migration files.
- **Table Designer with Up/Down Migration Generator:**
  - Visual table creation and alteration with one-click generation of reversible migration scripts (`-- >>> UP MIGRATION` / `-- <<< DOWN MIGRATION`).
- **Server Administration & Real-Time Metrics:**
  - Live charts for Queries/sec (QPS) and Active Connections (Threads).
  - Live `SHOW FULL PROCESSLIST` with instant `🛑 Kill Query` action.
  - **Server Variables Inspector:** Filterable real-time browser for `SHOW VARIABLES` with fast search and copy.
- **Snippets & Query Bookmarks:**
  - Save, organize, and load frequent queries with one click; filter history and snippets instantly.
- **Dockable AI SQL Copilot & CLI Assistant:**
  - Automatically injects compact DDL (`TABLE ...`, `FK ...`) of the active database into prompts.
  - Supports **Ollama**, **OpenAI-Compatible APIs**, **Anthropic Claude**, **Google Gemini**, and **Local CLI commands** (`agy`, `llm`, etc.).
  - One-click **`🔧 Fix Query with AI`** button whenever a SQL query returns an error.

---

## 📦 Download Pre-built Binaries

Every push to `main` automatically builds and publishes ready-to-run installers on the [**Latest Release (`latest`)**](https://github.com/juancastingo/sql-rusty/releases/tag/latest):

| Platform | Package | Install / Run |
| :--- | :--- | :--- |
| **Linux (Ubuntu / Debian)** | `.deb` / `.tar.gz` | `sudo apt install ./sql-rusty_*.deb` |
| **Windows (x86_64)** | `.exe` / `.zip` | Download and run `sql-rusty-windows-x86_64.exe` |
| **macOS (Apple Silicon)** | `.dmg` | Open `sql-rusty-macos-arm64.dmg` and drag `SQL-Rusty.app` to Applications |

### Install via APT Repository (Ubuntu / Debian)
Once the APT repository is published on GitHub Pages, you can install and receive updates directly with `apt`:

```bash
curl -fsSL https://juancastingo.github.io/sql-rusty/KEY.gpg | sudo gpg --dearmor -o /usr/share/keyrings/sql-rusty.gpg
echo "deb [signed-by=/usr/share/keyrings/sql-rusty.gpg] https://juancastingo.github.io/sql-rusty stable main" | sudo tee /etc/apt/sources.list.d/sql-rusty.list
sudo apt update
sudo apt install sql-rusty
```

---

## 🚀 Building & Running on Ubuntu

### System Prerequisites (Ubuntu / Debian)
```bash
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev libgtk-3-dev \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev \
    libfontconfig1-dev libwayland-dev libx11-dev libgl1-mesa-dev
```

### Run the Application (Development / Direct)
```bash
cargo run --release
```

### Install Globally or User-Wide
You can install the compiled binary directly into your user path:

**Option A: Cargo Install (installs to `~/.cargo/bin/sql-rusty`)**
```bash
cargo install --path .
```

**Option B: Copy to `~/.local/bin` or `/usr/local/bin`**
```bash
# Build release binary
cargo build --release

# Install for current user:
mkdir -p ~/.local/bin
cp target/release/sql-rusty ~/.local/bin/

# Or system-wide (requires sudo):
sudo cp target/release/sql-rusty /usr/local/bin/
```

### Desktop Shortcut (Ubuntu Application Launcher)
To add SQL-Rusty to your desktop application menu with its application icon (using [`packaging/linux/sql-rusty.desktop`](./packaging/linux/sql-rusty.desktop)):
```bash
mkdir -p ~/.local/share/icons/hicolor/256x256/apps
cp assets/icon.png ~/.local/share/icons/hicolor/256x256/apps/sql-rusty.png

mkdir -p ~/.local/share/applications
cp packaging/linux/sql-rusty.desktop ~/.local/share/applications/sql-rusty.desktop
```

### Use with AI agents (MCP)
`sql-rusty` can run as a headless [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) server over `stdio` so Claude Desktop, Cursor, or other MCP clients can inspect schemas and run read-only queries against any saved connection profile (or the built-in `demo` sandbox):

```bash
sql-rusty mcp --profile "Local Dev" --max-rows 200
```

Options:
- `--profile <name|id>`: Saved connection profile name/ID (or `demo`).
- `--database <db>`: Override the default database.
- `--max-rows <n>`: Row cap for `run_query` (default `200`, max `10000`).
- `--allow-writes`: Permit write/DDL statements (disabled by default; profiles marked `read_only` always remain read-only).

Example Claude Desktop / Cursor MCP config:
```json
{
  "mcpServers": {
    "sql-rusty": {
      "command": "sql-rusty",
      "args": ["mcp", "--profile", "Local Dev"]
    }
  }
}
```

### Run Unit Tests
```bash
cargo test
```

### Run Integration Tests (MySQL 8 / MariaDB)
```bash
docker run -d -p 3306:3306 -e MYSQL_ROOT_PASSWORD=root mysql:8.4
SQL_RUSTY_IT_HOST=127.0.0.1 SQL_RUSTY_IT_USER=root SQL_RUSTY_IT_PASSWORD=root \
  cargo test db_integration_tests -- --test-threads=1
```

### Reporting Bugs & Logs
Daily rotating logs are written to `~/.config/sql-rusty/logs/sql-rusty.log.YYYY-MM-DD` (or your OS config directory). You can open this folder from the Command Palette (`Ctrl+K` → **Open logs folder**).
To capture verbose SQL/AI diagnostic logs:
```bash
SQL_RUSTY_LOG=debug cargo run
```

> **Migrating from MySQL-Rusty:** On first launch, if `~/.config/sql-rusty` does not yet exist and `~/.config/mysql-rusty` is present, user data (`config.json`, `history.sqlite3`, and `queries/`) is non-destructively copied over (logs are skipped and the legacy directory is kept intact). Stored credentials under the legacy `"mysql-rusty"` OS keyring service are transparently read and migrated forward to `"sql-rusty"`, and `MYSQL_RUSTY_*` environment variables remain accepted as fallbacks for `SQL_RUSTY_*`.

### Translations
UI strings are localized via `rust-i18n` in [`locales/en.yml`](./locales/en.yml) and [`locales/es.yml`](./locales/es.yml). You can switch between **Follow System**, **English**, and **Español** under **AI & App Settings → Appearance → Language**. To add a new language, copy `locales/en.yml` to `locales/<lang>.yml`, translate the values, and register the locale in Settings.

---

## 🗺 Architecture & Plan
See [`ARCHITECTURE_AND_PLAN.md`](./ARCHITECTURE_AND_PLAN.md) for the detailed architectural blueprint and verified implementation phases.

## 🤝 Contributing & License
- Contributions are welcome! Please read [`CONTRIBUTING.md`](./CONTRIBUTING.md) before opening a PR.
- Dual-licensed under [`MIT`](./LICENSE-MIT) OR [`Apache-2.0`](./LICENSE-APACHE).
