#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Reports, as Markdown, how long CI took over the last days: python3 scripts/quality/usage.py <days>

Runner minutes are the jobs' own time added up, whoever started them. Needs: gh, GH_TOKEN (actions: read),
GITHUB_REPOSITORY.
"""

import json
import os
import subprocess
import sys
from collections import defaultdict
from datetime import datetime, timedelta, timezone
from statistics import median


WORKFLOWS = ("ci.yml", "ci-images.yml", "scheduled.yml", "release.yml")
# Each run is a request of its own, and a workflow's token may make 1,000 an hour.
MOST = 400


def api(path: str, field: str) -> list[dict]:
    out = subprocess.run(["gh", "api", "--paginate", "--jq", f".{field}[] | @json",
                          f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"],
                         check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    return [json.loads(line) for line in out.splitlines()]


def minutes(start: str, end: str) -> float:
    read = lambda t: datetime.fromisoformat(t.replace("Z", "+00:00"))
    return max(0.0, (read(end) - read(start)).total_seconds() / 60)


def table(jobs: list[dict]) -> list[str]:
    groups: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for j in jobs:
        groups[(j["workflow"], j["name"])].append(j)
    rows = []
    for (workflow, name), of in groups.items():
        times = [j["minutes"] for j in of if j["conclusion"] == "success"]
        failed = sum(j["conclusion"] in ("failure", "timed_out") for j in of)
        rows.append((sum(j["minutes"] for j in of), workflow, name, len(of), failed, times))
    rows.sort(key=lambda r: -r[0])
    out = ["| Job | Runs | Failed | Median | Longest | Minutes in all |", "|---|---|---|---|---|---|"]
    for total, workflow, name, runs, failed, times in rows[:30]:
        middle = f"{median(times):.0f} | {max(times):.0f}" if times else "none | none"
        out.append(f"| {workflow}: {name} | {runs} | {failed} | {middle} | {total:.0f} |")
    return out


def main() -> int:
    days = int(sys.argv[1])
    since = (datetime.now(timezone.utc) - timedelta(days=days)).strftime("%Y-%m-%dT%H:%M:%SZ")
    runs = []
    for workflow in WORKFLOWS:
        runs += api(f"actions/workflows/{workflow}/runs?per_page=100&status=completed&created=%3E{since}", "workflow_runs")
    runs = sorted(runs, key=lambda r: r["created_at"], reverse=True)
    found, runs = len(runs), runs[:MOST]
    jobs = []
    for run in runs:
        for job in api(f"actions/runs/{run['id']}/jobs?per_page=100", "jobs"):
            if job["conclusion"] != "skipped" and job["started_at"] and job["completed_at"]:
                jobs.append({"workflow": run["name"], "name": job["name"], "conclusion": job["conclusion"],
                             "minutes": minutes(job["started_at"], job["completed_at"])})
    print(f"## CI over the last {days} days\n\n{len(runs)} runs, {len(jobs)} jobs, "
          f"{sum(j['minutes'] for j in jobs):.0f} runner minutes.\n")
    if found > len(runs):
        print(f"Only the newest {MOST} of {found} runs were counted.\n")
    print("\n".join(table(jobs)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
