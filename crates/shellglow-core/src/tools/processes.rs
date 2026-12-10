// SPDX-License-Identifier: GPL-3.0-only
//! Running programs.

use super::{CommandRunner, Platform, csv_fields};
use crate::Result;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub user: Option<String>,
    /// Percent of one processor (Linux).
    pub cpu: Option<f32>,
    /// Percent of all memory (Linux).
    pub memory_percent: Option<f32>,
    /// Bytes of memory in use (Windows).
    pub memory: Option<u64>,
    /// Processor time used so far, `h:mm:ss` (Windows).
    pub cpu_time: Option<String>,
    /// Title of its window (Windows).
    pub window: Option<String>,
}

/// Read what `tasklist /fo csv /v` prints. Columns go by position, because their names are translated.
pub fn parse_tasklist(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut f = csv_fields(line).into_iter();
            let name = f.next()?;
            let pid = f.next()?.trim().parse().ok()?;
            let memory = f.nth(2)?.chars().filter(char::is_ascii_digit).collect::<String>();
            let user = f.nth(1).filter(|u| !u.is_empty() && u != "N/A");
            let cpu_time = f.next().filter(|t| !t.is_empty());
            let window = f.next().filter(|w| !w.is_empty() && w != "N/A");
            let memory = memory.parse::<u64>().ok().and_then(|kb| kb.checked_mul(1024));
            Some(Process { pid, name, user, memory, cpu_time, window, ..Process::default() })
        })
        .collect()
}

/// Read what `ps -eo pid,ppid,user,pcpu,pmem,comm` prints.
pub fn parse_ps(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut rest = line;
            let mut word = || {
                let start = rest.trim_start();
                let (first, after) = start.split_once(char::is_whitespace).unwrap_or((start, ""));
                rest = after;
                Some(first).filter(|w| !w.is_empty())
            };
            let pid = word()?.parse().ok()?;
            let parent = word()?.parse().ok();
            let user = word()?.to_string();
            let cpu = word()?.replace(',', ".").parse().ok();
            let memory_percent = word()?.replace(',', ".").parse().ok();
            // Names may hold spaces.
            let name = rest.trim().to_string();
            Some(Process { pid, parent, name, user: Some(user), cpu, memory_percent, ..Process::default() })
        })
        .collect()
}

/// Every program running on the system `runner` reaches.
pub async fn list(runner: &dyn CommandRunner, platform: Platform) -> Result<Vec<Process>> {
    Ok(match platform {
        Platform::Windows => parse_tasklist(&runner.run("tasklist", &["/fo", "csv", "/v"]).await?),
        Platform::Linux => parse_ps(&runner.run("ps", &["-eo", "pid,ppid,user,pcpu,pmem,comm"]).await?),
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::Recorded;
    use super::*;

    const TASKLIST: &str = "\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\",\"Status\",\"User Name\",\"CPU Time\",\"Window Title\"\r\n\"System\",\"4\",\"Services\",\"0\",\"9,132 K\",\"Unknown\",\"N/A\",\"1:02:03\",\"N/A\"\r\n\"notepad.exe\",\"4242\",\"Console\",\"1\",\"12.345 K\",\"Running\",\"PC\\Ana\",\"0:00:01\",\"a, b - Notepad\"\r\n";
    const PS: &str = "    PID    PPID USER     %CPU %MEM COMMAND\n      1       0 root      0.0  0.1 systemd\n   2048       1 ana       12.5  3,4 Web Content\n";

    #[test]
    fn tasklist_rows_parse() {
        let rows = parse_tasklist(TASKLIST);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].pid, rows[0].memory, rows[0].user.clone()), (4, Some(9132 * 1024), None));
        assert_eq!(rows[1].name, "notepad.exe");
        assert_eq!(rows[1].memory, Some(12345 * 1024));
        assert_eq!(rows[1].user.as_deref(), Some("PC\\Ana"));
        assert_eq!(rows[1].cpu_time.as_deref(), Some("0:00:01"));
        assert_eq!(rows[1].window.as_deref(), Some("a, b - Notepad"));
    }

    #[test]
    fn ps_rows_parse() {
        let rows = parse_ps(PS);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].pid, rows[0].parent, rows[0].name.as_str()), (1, Some(0), "systemd"));
        assert_eq!((rows[1].cpu, rows[1].memory_percent), (Some(12.5), Some(3.4)));
        assert_eq!((rows[1].name.as_str(), rows[1].user.as_deref()), ("Web Content", Some("ana")));
    }

    #[tokio::test]
    async fn listing_goes_through_the_runner() {
        let runner =
            Recorded::new(&[("tasklist /fo csv /v", TASKLIST), ("ps -eo pid,ppid,user,pcpu,pmem,comm", PS)]);
        assert_eq!(list(&runner, Platform::Windows).await.unwrap().len(), 2);
        assert_eq!(list(&runner, Platform::Linux).await.unwrap().len(), 2);
    }

    #[test]
    fn memory_too_big_to_count_is_left_out() {
        let rows = parse_tasklist(
            "\"x\",\"7\",\"C\",\"1\",\"18014398509481984 K\",\"R\",\"N/A\",\"0:00:01\",\"N/A\"",
        );
        assert_eq!((rows.len(), rows[0].memory), (1, None));
    }
}
