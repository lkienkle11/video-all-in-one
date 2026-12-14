//! The SQLite implementation of the core's job store port.

use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use vaio_core::domain::job::{FailureKind, JobId, JobKind, JobState};
use vaio_core::ports::{JobStore, StoreError, StoredJob};

use crate::database::Database;
use crate::job_rows::{failure_kind_text, kind_text, state_text, JobRow, SELECT_JOBS};

/// Stores jobs in the database. One connection sits behind a mutex; each call is one transaction
/// (or one statement) on it.
pub struct SqliteJobStore {
    conn: Mutex<Connection>,
    now_ms: fn() -> i64,
}

impl SqliteJobStore {
    /// Takes ownership of an open, migrated database.
    pub fn new(database: Database) -> Self {
        let (conn, now_ms) = database.into_parts();
        Self {
            conn: Mutex::new(conn),
            now_ms,
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.conn
            .lock()
            .map_err(|_| StoreError::Backend("the job store lock is poisoned".to_string()))
    }
}

fn backend(err: rusqlite::Error) -> StoreError {
    StoreError::Backend(err.to_string())
}

#[cfg(test)]
#[test]
fn failure_kind_duration_mismatch_survives_reopening_the_store() {
    let dir = crate::test_support::TempDir::new("duration-mismatch");
    let path = dir.database();
    let store = SqliteJobStore::new(Database::open(&path).unwrap());
    let id = store.insert(JobKind::Cut, "{}").unwrap();
    store.transition(id, JobState::Running, None).unwrap();
    store
        .transition_with_failure_kind(
            id,
            JobState::Failed,
            Some("export duration differs from expected"),
            Some(FailureKind::DurationMismatch),
        )
        .unwrap();
    drop(store);

    let reopened = SqliteJobStore::new(Database::open(&path).unwrap());
    let job = reopened.get(id).unwrap().job;
    assert_eq!(job.state(), JobState::Failed);
    assert_eq!(job.failure_kind(), Some(FailureKind::DurationMismatch));
}

/// Reads one job on `conn`, which may be a transaction.
fn load(conn: &Connection, id: JobId) -> Result<StoredJob, StoreError> {
    let sql = format!("{SELECT_JOBS} WHERE id = ?1");
    match conn.query_row(&sql, [id.0], JobRow::read) {
        Ok(row) => row.into_stored(),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(StoreError::NotFound(id)),
        Err(err) => Err(backend(err)),
    }
}

impl JobStore for SqliteJobStore {
    fn insert(&self, kind: JobKind, payload: &str) -> Result<JobId, StoreError> {
        let conn = self.lock()?;
        let now = (self.now_ms)();
        conn.execute(
            "INSERT INTO jobs (kind, state, error, payload, created_at_ms, updated_at_ms) \
             VALUES (?1, ?2, NULL, ?3, ?4, ?4)",
            params![kind_text(kind), state_text(JobState::Queued), payload, now],
        )
        .map_err(backend)?;
        Ok(JobId(conn.last_insert_rowid()))
    }

    fn insert_many(&self, items: &[(JobKind, &str)]) -> Result<Vec<JobId>, StoreError> {
        if items.is_empty() {
            return Ok(vec![]);
        }
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(backend)?;
        let now = (self.now_ms)();
        let mut ids = Vec::with_capacity(items.len());
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO jobs (kind, state, error, payload, created_at_ms, updated_at_ms) \
                     VALUES (?1, ?2, NULL, ?3, ?4, ?4)",
                )
                .map_err(backend)?;
            for (kind, payload) in items {
                stmt.execute(params![
                    kind_text(*kind),
                    state_text(JobState::Queued),
                    payload,
                    now
                ])
                .map_err(backend)?;
                ids.push(JobId(tx.last_insert_rowid()));
            }
        }
        // Dropping `tx` on an early return rolls every row back.
        tx.commit().map_err(backend)?;
        Ok(ids)
    }

    fn get(&self, id: JobId) -> Result<StoredJob, StoreError> {
        let conn = self.lock()?;
        load(&conn, id)
    }

    fn list(&self) -> Result<Vec<StoredJob>, StoreError> {
        let conn = self.lock()?;
        let sql = format!("{SELECT_JOBS} ORDER BY id ASC");
        let mut stmt = conn.prepare(&sql).map_err(backend)?;
        let rows = stmt.query_map([], JobRow::read).map_err(backend)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row.map_err(backend)?.into_stored()?);
        }
        Ok(jobs)
    }

    fn transition_with_failure_kind(
        &self,
        id: JobId,
        to: JobState,
        error: Option<&str>,
        failure_kind: Option<FailureKind>,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(backend)?;
        let mut job = load(&tx, id)?.job;
        job.transition_with_failure_kind(to, error.map(String::from), failure_kind)
            .map_err(StoreError::InvalidTransition)?;
        let now = (self.now_ms)();
        tx.execute(
            "UPDATE jobs SET state = ?1, error = ?2, failure_kind = ?3, updated_at_ms = ?4 WHERE id = ?5",
            params![
                state_text(job.state()),
                job.error(),
                job.failure_kind().map(failure_kind_text),
                now,
                id.0
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)
    }

    fn recover_interrupted(&self) -> Result<Vec<JobId>, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(backend)?;
        let ids = {
            let mut stmt = tx
                .prepare("SELECT id FROM jobs WHERE state = ?1 ORDER BY id ASC")
                .map_err(backend)?;
            let rows = stmt
                .query_map([state_text(JobState::Running)], |row| row.get::<_, i64>(0))
                .map_err(backend)?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row.map_err(backend)?);
            }
            ids
        };
        let now = (self.now_ms)();
        tx.execute(
            "UPDATE jobs SET state = ?1, error = ?2, updated_at_ms = ?3 WHERE state = ?4",
            params![
                state_text(JobState::Failed),
                "interrupted",
                now,
                state_text(JobState::Running)
            ],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        Ok(ids.into_iter().map(JobId).collect())
    }

    fn claim_next(&self) -> Result<Option<StoredJob>, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(backend)?;
        let next: Option<i64> = tx
            .query_row(
                "SELECT id FROM jobs WHERE state = ?1 ORDER BY id ASC LIMIT 1",
                [state_text(JobState::Queued)],
                |row| row.get(0),
            )
            .optional()
            .map_err(backend)?;
        let Some(id) = next else {
            return Ok(None);
        };
        let mut stored = load(&tx, JobId(id))?;
        stored
            .job
            .transition(JobState::Running, None)
            .map_err(StoreError::InvalidTransition)?;
        let now = (self.now_ms)();
        tx.execute(
            "UPDATE jobs SET state = ?1, error = NULL, updated_at_ms = ?2 WHERE id = ?3",
            params![state_text(stored.job.state()), now, id],
        )
        .map_err(backend)?;
        tx.commit().map_err(backend)?;
        stored.updated_at_ms = now;
        Ok(Some(stored))
    }

    fn list_by_state(&self, state: JobState) -> Result<Vec<StoredJob>, StoreError> {
        let conn = self.lock()?;
        let sql = format!("{SELECT_JOBS} WHERE state = ?1 ORDER BY id ASC");
        let mut stmt = conn.prepare(&sql).map_err(backend)?;
        let rows = stmt
            .query_map([state_text(state)], JobRow::read)
            .map_err(backend)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row.map_err(backend)?.into_stored()?);
        }
        Ok(jobs)
    }
}
