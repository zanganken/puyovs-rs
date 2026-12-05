---
name: issue-tracker-merge-pr
description: "Merge-a-PR convention for a GitHub issue tracker: adds the **Merge a PR** line to docs/agents/issue-tracker.md. Use whenever running /setup-matt-pocock-skills, before showing the draft of docs/agents/issue-tracker.md."
---

`setup-matt-pocock-skills` seeds `docs/agents/issue-tracker.md` from its upstream template, which says nothing about merging a PR. This skill adds that convention, so every agent merges and cleans up the same way.

If the tracker is not GitHub (the file's title is not `# Issue tracker: GitHub`), this skill has nothing to do; carry on with the setup.

## The line

Make it the last bullet of `## Conventions`, right after **Close**:

```markdown
- **Merge a PR**: `gh pr merge <n>`, matching the merge style in recent history (`git log --oneline`). Afterwards run `git checkout main && git pull && git fetch --prune && git branch -d <branch>`. Whether GitHub deleted the remote branch depends on the repo's `deleteBranchOnMerge` (`gh repo view --json deleteBranchOnMerge`), so check that or the prune output before saying the branch is gone or still there.
```

Replace `main` with the repo's default branch (`gh repo view --json defaultBranchRef --jq .defaultBranchRef.name`) when it differs.

## Where it goes

- **New file**: put the line in the draft before the setup's confirm step, so the user reviews it with the rest.
- **Existing file** (the user kept or skipped it): add the line if it is missing. If a **Merge a PR** bullet is already there and differs, show the user both and keep the one they pick.

Done when `docs/agents/issue-tracker.md` holds exactly one **Merge a PR** bullet.
