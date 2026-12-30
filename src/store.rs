use crate::models::{TestCase, TestRun};
use rusqlite::{params, Connection};
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Store {
    conn: Mutex<Connection>,
    pub path: PathBuf,
}
impl Store {
    pub fn open_default() -> Self { Self::open(crate::paths::db_file()) }
    pub fn open(path: PathBuf) -> Self {
        crate::paths::ensure_parent(&path);
        let conn = Connection::open(&path).expect("open sqlite db");
        let _ = conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;\
             CREATE TABLE IF NOT EXISTS cases(id TEXT PRIMARY KEY, updated_at REAL, json TEXT);\
             CREATE TABLE IF NOT EXISTS runs(id TEXT PRIMARY KEY, started_at REAL, json TEXT);"
        );
        Self { conn: Mutex::new(conn), path }
    }
    pub fn save_run(&self, run: &TestRun) -> Result<(), String> {
        let json = serde_json::to_string(run).map_err(|e| e.to_string())?;
        let ts = chrono::DateTime::parse_from_rfc3339(&run.started_at).map(|d| d.timestamp() as f64)
            .unwrap_or_else(|_| chrono::Utc::now().timestamp() as f64);
        let c = self.conn.lock().map_err(|e| e.to_string())?;
        c.execute("INSERT OR REPLACE INTO runs(id, started_at, json) VALUES(?1, ?2, ?3)",
                  params![run.id, ts, json]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn save_case(&self, tc: &TestCase) -> Result<(), String> {
        let json = serde_json::to_string(tc).map_err(|e| e.to_string())?;
        let c = self.conn.lock().map_err(|e| e.to_string())?;
        c.execute("INSERT OR REPLACE INTO cases(id, updated_at, json) VALUES(?1, ?2, ?3)",
                  params![tc.id, chrono::Utc::now().timestamp() as f64, json]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn load_runs(&self) -> Vec<TestRun> {
        let Ok(c) = self.conn.lock() else { return Vec::new(); };
        let mut stmt = match c.prepare("SELECT json FROM runs ORDER BY started_at DESC") { Ok(s) => s, Err(_) => return Vec::new() };
        let rows = stmt.query_map([], |r| r.get::<_, String>(0));
        let Ok(rows) = rows else { return Vec::new(); };
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(run) = serde_json::from_str::<TestRun>(&row) { out.push(run); }
        }
        out
    }
    pub fn get_run(&self, id: &str) -> Option<TestRun> {
        let c = self.conn.lock().ok()?;
        let mut stmt = c.prepare("SELECT json FROM runs WHERE id = ?1").ok()?;
        let json: String = stmt.query_row(params![id], |r| r.get(0)).ok()?;
        serde_json::from_str(&json).ok()
    }
    pub fn load_cases(&self) -> Vec<TestCase> {
        let Ok(c) = self.conn.lock() else { return Vec::new(); };
        let mut stmt = match c.prepare("SELECT json FROM cases ORDER BY updated_at DESC") { Ok(s) => s, Err(_) => return Vec::new() };
        let rows = stmt.query_map([], |r| r.get::<_, String>(0));
        let Ok(rows) = rows else { return Vec::new(); };
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(tc) = serde_json::from_str::<TestCase>(&row) { out.push(tc); }
        }
        out
    }
    pub fn delete_run(&self, id: &str) {
        if let Ok(c) = self.conn.lock() { let _ = c.execute("DELETE FROM runs WHERE id=?1", params![id]); }
    }
}
