use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use std::fs::File;
use fs2::FileExt;

/// Represents a captured command execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandEntry {
    pub command: String,
    pub exit_code: i32,
    pub timestamp: u64,
    pub stdout: String,
    pub stderr: String,
    pub working_dir: PathBuf,
    pub shell_pid: u32,
}

/// Manages storage and retrieval of command output
pub struct OutputStore {
    max_output_size: usize, // 64KB limit
    connection: Connection,
    _lock_file: File, // Keep lock file handle to maintain lock
}

impl OutputStore {
    /// Create a new OutputStore with default configuration
    pub fn new() -> Result<Self> {
        let storage_path = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".shellf");
        
        Self::new_with_path(storage_path)
    }

    /// Create a new OutputStore with custom storage path
    pub fn new_with_path(storage_path: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&storage_path)?;
        
        // Create and acquire lock file for concurrent access protection
        let lock_path = storage_path.join("commands.lock");
        let lock_file = File::create(&lock_path)
            .with_context(|| format!("Failed to create lock file at {:?}", lock_path))?;
        lock_file.lock_exclusive()
            .with_context(|| "Failed to acquire exclusive lock")?;
        
        let db_path = storage_path.join("commands.db");
        let connection = Connection::open(&db_path)
            .with_context(|| format!("Failed to open database at {:?}", db_path))?;
        
        let mut store = Self {
            max_output_size: 64 * 1024, // 64KB
            connection,
            _lock_file: lock_file,
        };
        
        store.initialize_database()?;
        store.cleanup_old_entries()?; // Clean up on startup
        Ok(store)
    }

    /// Create a new OutputStore for testing with temporary storage
    #[cfg(test)]
    pub fn new_temp() -> Result<Self> {
        // Use in-memory database for tests to avoid file system issues
        let connection = Connection::open(":memory:")?;
        
        // Create a dummy lock file that we don't actually use in tests
        let temp_dir = tempfile::tempdir()?;
        let storage_path = temp_dir.path().to_path_buf();
        let lock_path = storage_path.join("commands.lock");
        let lock_file = File::create(&lock_path)?;
        
        let mut store = Self {
            max_output_size: 64 * 1024,
            connection,
            _lock_file: lock_file,
        };
        
        store.initialize_database()?;
        
        // Keep temp_dir alive by leaking it for tests
        std::mem::forget(temp_dir);
        
        Ok(store)
    }

    /// Initialize the database schema
    fn initialize_database(&mut self) -> Result<()> {
        self.connection.execute(
            "CREATE TABLE IF NOT EXISTS command_entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                command TEXT NOT NULL,
                exit_code INTEGER NOT NULL,
                timestamp INTEGER NOT NULL,
                stdout TEXT NOT NULL,
                stderr TEXT NOT NULL,
                working_dir TEXT NOT NULL,
                shell_pid INTEGER NOT NULL,
                created_at INTEGER NOT NULL DEFAULT (strftime('%s', 'now'))
            )",
            [],
        )?;

        // Create index for efficient queries by shell_pid and timestamp
        self.connection.execute(
            "CREATE INDEX IF NOT EXISTS idx_shell_pid_timestamp ON command_entries(shell_pid, timestamp DESC)",
            [],
        )?;

        Ok(())
    }

    /// Store a command entry (both successful and failed commands)
    pub fn store_command(&mut self, entry: CommandEntry) -> Result<()> {
        // Truncate output if it exceeds size limit
        let stdout = Self::truncate_output(&entry.stdout, self.max_output_size);
        let stderr = Self::truncate_output(&entry.stderr, self.max_output_size);

        let working_dir_str = entry.working_dir.to_string_lossy();

        self.connection.execute(
            "INSERT INTO command_entries (command, exit_code, timestamp, stdout, stderr, working_dir, shell_pid)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.command,
                entry.exit_code,
                entry.timestamp,
                stdout,
                stderr,
                working_dir_str.as_ref(),
                entry.shell_pid
            ],
        )?;

        // Enforce per-session entry limit after insertion
        self.enforce_session_entry_limit(entry.shell_pid)?;

        Ok(())
    }

    /// Get recent commands for context (last N commands from current shell session)
    pub fn get_recent_commands(&self, limit: usize) -> Vec<CommandEntry> {
        // Try to get parent shell PID, fallback to getting recent commands from any session
        if let Ok(parent_pid) = std::env::var("PPID").map(|p| p.parse::<u32>().unwrap_or(0)) {
            if parent_pid > 0 {
                let commands = self.get_recent_commands_for_session(parent_pid, limit);
                if !commands.is_empty() {
                    return commands;
                }
            }
        }
        
        // Fallback: get recent commands from any session
        let mut stmt = self.connection.prepare(
            "SELECT command, exit_code, timestamp, stdout, stderr, working_dir, shell_pid
             FROM command_entries
             ORDER BY timestamp DESC
             LIMIT ?1"
        ).unwrap();

        let entries = stmt.query_map([limit as u32], |row| {
            Ok(CommandEntry {
                command: row.get(0)?,
                exit_code: row.get(1)?,
                timestamp: row.get(2)?,
                stdout: row.get(3)?,
                stderr: row.get(4)?,
                working_dir: PathBuf::from(row.get::<_, String>(5)?),
                shell_pid: row.get(6)?,
            })
        }).unwrap();

        entries.filter_map(|e| e.ok()).collect()
    }
    
    /// Get recent commands for a specific shell session
    pub fn get_recent_commands_for_session(&self, shell_pid: u32, limit: usize) -> Vec<CommandEntry> {
        let mut stmt = self.connection.prepare(
            "SELECT command, exit_code, timestamp, stdout, stderr, working_dir, shell_pid
             FROM command_entries
             WHERE shell_pid = ?1
             ORDER BY timestamp DESC
             LIMIT ?2"
        ).unwrap();

        let entries = stmt.query_map([shell_pid, limit as u32], |row| {
            Ok(CommandEntry {
                command: row.get(0)?,
                exit_code: row.get(1)?,
                timestamp: row.get(2)?,
                stdout: row.get(3)?,
                stderr: row.get(4)?,
                working_dir: PathBuf::from(row.get::<_, String>(5)?),
                shell_pid: row.get(6)?,
            })
        }).unwrap();

        entries.filter_map(|e| e.ok()).collect()
    }

    /// Clean up old entries based on retention policy (7 days)
    pub fn cleanup_old_entries(&mut self) -> Result<()> {
        let retention_seconds = 7 * 24 * 60 * 60; // 7 days
        let cutoff_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_secs() as i64 - retention_seconds;

        let deleted_count = self.connection.execute(
            "DELETE FROM command_entries WHERE timestamp < ?1",
            params![cutoff_time],
        )?;

        if deleted_count > 0 {
            // Vacuum database to reclaim space after deletion
            self.connection.execute("VACUUM", [])?;
        }

        Ok(())
    }

    /// Enforce maximum entry count limit per session (10 entries per shell session)
    fn enforce_session_entry_limit(&mut self, shell_pid: u32) -> Result<()> {
        let session_limit = 10; // Keep only last 10 commands per session
        
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM command_entries WHERE shell_pid = ?1",
            [shell_pid],
            |row| row.get(0),
        )?;

        if count > session_limit {
            let excess = count - session_limit;
            self.connection.execute(
                "DELETE FROM command_entries
                 WHERE shell_pid = ?1 AND id IN (
                     SELECT id FROM command_entries
                     WHERE shell_pid = ?1
                     ORDER BY timestamp ASC
                     LIMIT ?2
                 )",
                params![shell_pid, excess],
            )?;
        }

        Ok(())
    }

    /// Truncate output to maximum size with indication
    fn truncate_output(output: &str, max_size: usize) -> String {
        if output.len() <= max_size {
            output.to_string()
        } else {
            // Reserve space for truncation message
            let truncation_msg = "... [truncated: output too long] ...\n";
            let available_size = max_size.saturating_sub(truncation_msg.len());
            
            // Take the last part of the output to preserve the most recent information
            let start_pos = output.len().saturating_sub(available_size);
            let truncated = &output[start_pos..];
            
            format!("{}{}", truncation_msg, truncated)
        }
    }

    /// Clear all entries for a specific shell session
    pub fn clear_session_entries(&mut self, shell_pid: u32) -> Result<()> {
        let deleted_count = self.connection.execute(
            "DELETE FROM command_entries WHERE shell_pid = ?1",
            params![shell_pid],
        )?;

        if deleted_count > 0 {
            // Vacuum database to reclaim space after deletion
            self.connection.execute("VACUUM", [])?;
        }

        Ok(())
    }

    /// Get count of stored entries (for testing)
    #[cfg(test)]
    pub fn count_entries(&self) -> usize {
        self.connection.query_row(
            "SELECT COUNT(*) FROM command_entries",
            [],
            |row| row.get::<_, i64>(0),
        ).unwrap_or(0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_store_failed_command() {
        let mut store = OutputStore::new_temp().unwrap();
        
        let entry = CommandEntry {
            command: "test command".to_string(),
            exit_code: 1,
            timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            stdout: "test output".to_string(),
            stderr: "test error".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        store.store_failed_command(entry).unwrap();
        assert_eq!(store.count_entries(), 1);
    }

    #[test]
    fn test_dont_store_successful_command() {
        let mut store = OutputStore::new_temp().unwrap();
        
        let entry = CommandEntry {
            command: "test command".to_string(),
            exit_code: 0, // Success
            timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            stdout: "test output".to_string(),
            stderr: "".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        store.store_failed_command(entry).unwrap();
        assert_eq!(store.count_entries(), 0);
    }

    #[test]
    fn test_get_latest_failure() {
        let mut store = OutputStore::new_temp().unwrap();
        
        let entry1 = CommandEntry {
            command: "first command".to_string(),
            exit_code: 1,
            timestamp: 1000,
            stdout: "output1".to_string(),
            stderr: "error1".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        let entry2 = CommandEntry {
            command: "second command".to_string(),
            exit_code: 2,
            timestamp: 2000,
            stdout: "output2".to_string(),
            stderr: "error2".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        store.store_failed_command(entry1).unwrap();
        store.store_failed_command(entry2).unwrap();
        
        let latest = store.get_latest_failure_for_session(12345).unwrap();
        assert_eq!(latest.command, "second command");
        assert_eq!(latest.timestamp, 2000);
    }

    #[test]
    fn test_output_truncation() {
        let mut store = OutputStore::new_temp().unwrap();
        
        // Create a large output that exceeds the 64KB limit
        let large_output = "x".repeat(70 * 1024); // 70KB
        
        let entry = CommandEntry {
            command: "test command".to_string(),
            exit_code: 1,
            timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            stdout: large_output,
            stderr: "".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        store.store_failed_command(entry).unwrap();
        
        let retrieved = store.get_latest_failure_for_session(12345).unwrap();
        assert!(retrieved.stdout.len() <= 64 * 1024);
        assert!(retrieved.stdout.contains("truncated: output too long"));
    }

    #[test]
    fn test_entry_count_limit() {
        let mut store = OutputStore::new_temp().unwrap();
        
        // Add more entries than the session limit (10) for the same shell PID
        for i in 0..15 {
            let entry = CommandEntry {
                command: format!("command {}", i),
                exit_code: 1,
                timestamp: i as u64,
                stdout: "output".to_string(),
                stderr: "error".to_string(),
                working_dir: PathBuf::from("/tmp"),
                shell_pid: 12345,
            };
            store.store_failed_command(entry).unwrap();
        }
        
        // Should be limited to 10 entries per session
        let session_commands = store.get_recent_commands_for_session(12345, 20);
        assert_eq!(session_commands.len(), 10);
    }

    #[test]
    fn test_cleanup_old_entries() {
        let mut store = OutputStore::new_temp().unwrap();
        
        let old_timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() - (8 * 24 * 60 * 60); // 8 days ago (older than 7 day retention)
        
        let recent_timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() - (3 * 24 * 60 * 60); // 3 days ago (within retention)
        
        // Add old entry
        let old_entry = CommandEntry {
            command: "old command".to_string(),
            exit_code: 1,
            timestamp: old_timestamp,
            stdout: "old output".to_string(),
            stderr: "old error".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        // Add recent entry
        let recent_entry = CommandEntry {
            command: "recent command".to_string(),
            exit_code: 1,
            timestamp: recent_timestamp,
            stdout: "recent output".to_string(),
            stderr: "recent error".to_string(),
            working_dir: PathBuf::from("/tmp"),
            shell_pid: 12345,
        };
        
        store.store_failed_command(old_entry).unwrap();
        store.store_failed_command(recent_entry).unwrap();
        
        assert_eq!(store.count_entries(), 2);
        
        // Clean up old entries
        store.cleanup_old_entries().unwrap();
        
        // Only recent entry should remain
        assert_eq!(store.count_entries(), 1);
        
        let remaining = store.get_latest_failure_for_session(12345).unwrap();
        assert_eq!(remaining.command, "recent command");
    }
}

impl Default for OutputStore {
    fn default() -> Self {
        Self::new().expect("Failed to create default OutputStore")
    }
}