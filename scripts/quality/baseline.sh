#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Fetches what main kept for the nearest commit this one starts from.
#
#   scripts/quality/baseline.sh <artifact> <commit> <folder>
#
# Writes `found=true` or `found=false` to $GITHUB_OUTPUT. Having none yet is not an error; failing to ask is.
# Anyone can open a pull request from a fork whose branch is called main and upload an artifact of the same
# name, so only artifacts of this repository's own main count, and only for a commit in this one's history.
# Needs: gh, jq, git with the history, GH_TOKEN (actions: read), GITHUB_REPOSITORY.
set -euo pipefail
artifact=$1 commit=$2 folder=$3

# All pages: an older commit's artifact is behind those of every later merge.
kept=$(gh api --paginate "repos/$GITHUB_REPOSITORY/actions/artifacts?name=$artifact&per_page=100" | jq -r '
  .artifacts[] | select(.expired | not)
  | select(.workflow_run.head_branch == "main" and .workflow_run.head_repository_id == .workflow_run.repository_id)
  | "\(.workflow_run.head_sha) \(.id)"')
id=
while read -r sha; do
  id=$(awk -v sha="$sha" '$1 == sha { print $2; exit }' <<< "$kept")
  if [ -n "$id" ]; then break; fi
done < <(git rev-list --first-parent --max-count=100 "$commit")
if [ -z "$id" ]; then
  echo "main has no $artifact for $commit or the 100 commits before it"
  echo "found=false" >> "$GITHUB_OUTPUT"
  exit 0
fi
mkdir -p "$folder"
gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$folder/baseline.zip"
unzip -q -o "$folder/baseline.zip" -d "$folder"
rm "$folder/baseline.zip"
echo "$artifact of main at $sha"
echo "found=true" >> "$GITHUB_OUTPUT"
