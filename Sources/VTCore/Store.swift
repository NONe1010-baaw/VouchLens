import Foundation
import SQLite3

private let SQLITE_TRANSIENT = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

/// 极简 SQLite 存储：用例与运行记录各存一张表，正文为 JSON。
public final class Store {
    public static let shared = Store()

    private var db: OpaquePointer?
    private let lock = NSLock()
    private let encoder: JSONEncoder
    private let decoder: JSONDecoder

    public init(path: String = AppPaths.dbURL.path) {
        encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        if sqlite3_open(path, &db) == SQLITE_OK {
            exec("""
            CREATE TABLE IF NOT EXISTS cases(
                id TEXT PRIMARY KEY,
                updated_at REAL NOT NULL,
                json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS runs(
                id TEXT PRIMARY KEY,
                started_at REAL NOT NULL,
                json TEXT NOT NULL
            );
            """)
        }
    }

    deinit {
        if let db { sqlite3_close(db) }
    }

    private func exec(_ sql: String) {
        var err: UnsafeMutablePointer<CChar>?
        if sqlite3_exec(db, sql, nil, nil, &err) != SQLITE_OK, let err {
            NSLog("VouchLens store exec error: \(String(cString: err))")
            sqlite3_free(err)
        }
    }

    // MARK: 用例

    public func loadCases() -> [TestCase] {
        lock.lock(); defer { lock.unlock() }
        var out: [TestCase] = []
        var stmt: OpaquePointer?
        let sql = "SELECT json FROM cases ORDER BY updated_at DESC"
        if sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK {
            while sqlite3_step(stmt) == SQLITE_ROW {
                if let c = sqlite3_column_text(stmt, 0),
                   let data = String(cString: c).data(using: .utf8),
                   let tc = try? decoder.decode(TestCase.self, from: data) {
                    out.append(tc)
                }
            }
        }
        sqlite3_finalize(stmt)
        return out
    }

    public func saveCase(_ tc: TestCase) {
        lock.lock(); defer { lock.unlock() }
        guard let data = try? encoder.encode(tc),
              let json = String(data: data, encoding: .utf8) else { return }
        var stmt: OpaquePointer?
        let sql = "INSERT INTO cases(id, updated_at, json) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET updated_at=excluded.updated_at, json=excluded.json"
        if sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_text(stmt, 1, tc.id, -1, SQLITE_TRANSIENT)
            sqlite3_bind_double(stmt, 2, tc.updatedAt.timeIntervalSince1970)
            sqlite3_bind_text(stmt, 3, json, -1, SQLITE_TRANSIENT)
            sqlite3_step(stmt)
        }
        sqlite3_finalize(stmt)
    }

    public func deleteCase(id: String) {
        lock.lock(); defer { lock.unlock() }
        var stmt: OpaquePointer?
        if sqlite3_prepare_v2(db, "DELETE FROM cases WHERE id=?", -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_text(stmt, 1, id, -1, SQLITE_TRANSIENT)
            sqlite3_step(stmt)
        }
        sqlite3_finalize(stmt)
    }

    // MARK: 运行记录

    public func loadRuns(limit: Int = 200) -> [TestRun] {
        lock.lock(); defer { lock.unlock() }
        var out: [TestRun] = []
        var stmt: OpaquePointer?
        let sql = "SELECT json FROM runs ORDER BY started_at DESC LIMIT ?"
        if sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_int(stmt, 1, Int32(limit))
            while sqlite3_step(stmt) == SQLITE_ROW {
                if let c = sqlite3_column_text(stmt, 0),
                   let data = String(cString: c).data(using: .utf8),
                   let run = try? decoder.decode(TestRun.self, from: data) {
                    out.append(run)
                }
            }
        }
        sqlite3_finalize(stmt)
        return out
    }

    public func loadRun(id: String) -> TestRun? {
        lock.lock(); defer { lock.unlock() }
        var stmt: OpaquePointer?
        var out: TestRun?
        if sqlite3_prepare_v2(db, "SELECT json FROM runs WHERE id=?", -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_text(stmt, 1, id, -1, SQLITE_TRANSIENT)
            if sqlite3_step(stmt) == SQLITE_ROW,
               let c = sqlite3_column_text(stmt, 0),
               let data = String(cString: c).data(using: .utf8) {
                out = try? decoder.decode(TestRun.self, from: data)
            }
        }
        sqlite3_finalize(stmt)
        return out
    }

    public func saveRun(_ run: TestRun) {
        lock.lock(); defer { lock.unlock() }
        guard let data = try? encoder.encode(run),
              let json = String(data: data, encoding: .utf8) else { return }
        var stmt: OpaquePointer?
        let sql = "INSERT INTO runs(id, started_at, json) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET started_at=excluded.started_at, json=excluded.json"
        if sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_text(stmt, 1, run.id, -1, SQLITE_TRANSIENT)
            sqlite3_bind_double(stmt, 2, run.startedAt.timeIntervalSince1970)
            sqlite3_bind_text(stmt, 3, json, -1, SQLITE_TRANSIENT)
            sqlite3_step(stmt)
        }
        sqlite3_finalize(stmt)
    }

    public func deleteRun(id: String) {
        lock.lock(); defer { lock.unlock() }
        var stmt: OpaquePointer?
        if sqlite3_prepare_v2(db, "DELETE FROM runs WHERE id=?", -1, &stmt, nil) == SQLITE_OK {
            sqlite3_bind_text(stmt, 1, id, -1, SQLITE_TRANSIENT)
            sqlite3_step(stmt)
        }
        sqlite3_finalize(stmt)
    }
}