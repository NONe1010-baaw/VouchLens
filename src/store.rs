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
    /// 清空本机全部判定记录（runs 与 cases），返回删除的 runs 条数。
    pub fn clear_runs(&self) -> Result<usize, String> {
        let c = self.conn.lock().map_err(|e| e.to_string())?;
        let n = c.execute("DELETE FROM runs", []).map_err(|e| e.to_string())?;
        let _ = c.execute("DELETE FROM cases", []);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Verdict;

    fn sample_run(id: &str) -> TestRun {
        TestRun {
            id: id.into(), case_id: "c".into(), case_title: "示例".into(),
            model_id: "qwen3-vl-4b".into(), model_name: "Qwen3-VL-4B".into(),
            started_at: "2026-12-30T05:00:00Z".into(), duration_sec: 1.0,
            overall: Verdict::Pass, checkpoints: vec![], evidence: vec![],
            report_path: None, source: Some("ui".into()), client: None, cross_validation: None, monitor: None,
        }
    }

    #[test]
    fn clear_runs_empties_history() {
        let dir = std::env::temp_dir().join(format!("vouchlens-store-test-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let store = Store::open(dir.clone());
        store.save_run(&sample_run("a")).unwrap();
        store.save_run(&sample_run("b")).unwrap();
        assert_eq!(store.load_runs().len(), 2);
        assert_eq!(store.clear_runs().unwrap(), 2);
        assert!(store.load_runs().is_empty());
        drop(store);
        let _ = std::fs::remove_file(&dir);
        let _ = std::fs::remove_file(format!("{}-wal", dir.display()));
        let _ = std::fs::remove_file(format!("{}-shm", dir.display()));
    }
}
