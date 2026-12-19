---
name: implement-spec-progress
description: "Progress comment for /implement-spec: one status table on the spec, edited in place at every ticket start, merge and user decision. Use whenever running /implement-spec, from the integration branch to the hand-over."
---

The maintainer follows the run on the spec, not in the agent's notes. Tickets stay open until step 8, so the **progress comment** is the one place the tracker shows what is running, what has merged, and what was decided along the way.

## 1. Create it (step 3)

Right after creating the integration branch, post one comment on the spec with the tracker's comment operation (see `docs/agents/issue-tracker.md`). Record its URL and id in the run's notes. From then on, edit that comment in place and never post a second one. On GitHub: `gh api --method PATCH repos/<owner>/<repo>/issues/comments/<id> -F body=@<file>`. If the tracker can't edit comments, keep the same content under a `## Progress` heading in the spec's body instead.

## 2. Contents

Write it for the maintainer: terse facts, commit SHAs in backticks, no narration.

- **Header**: the integration branch, linked, and one line on when tickets close (at the end, with outcome comments, the way the tracker closes work).
- **Ticket table**: one row per ticket, in task-graph order, with the ticket's number and title. The status is one of:
  - `pending`, with its open blockers if it has any (`pending (needs #45)`);
  - `🔄 running`;
  - `⏸ waiting on maintainer`, with the open question;
  - `✅ merged at <sha>`. Follow-up merges for the same ticket go on its row (`; follow-ups at <sha>, <sha>`).

  Escape `|` inside cells as `\|`.
- **Groups**: when the user splits the run into checkpoint groups, add a group table above the ticket table, with a status per group. Show ticket rows for the current group only, and collapse a finished group to one line: `✅ merged at <sha>, checkpoint passed`.
- **Evidence**: when the spec has a headline measure (conformance totals, a corpus pass rate, a benchmark), give its latest value and the commit it was measured at.
- **Decisions**: one line per decision the maintainer made during the run (an accepted deviation, a chosen option, a scope change), naming the ticket it touches. Group them under the checkpoint or stretch of the run they belong to.
- **Footer**: where the agent-side run state lives, if anywhere.

## 3. Keep it current

Edit the comment at each of these moments, before moving on to the next launch:

- an implementer starts on a ticket;
- a merge lands on the integration branch;
- the maintainer makes a decision, or a question to them opens or closes;
- a checkpoint is reached or passed.

It's current when every `--first-parent` merge on the integration branch appears in it with its SHA, every running implementer shows as `🔄 running`, and every decision the maintainer made is listed.

## 4. Hand-over (step 8)

Make a final edit: every row is `✅ merged`, the evidence is at its final value, and the comment links the PR (if any) and the code-review report. The ticket closing comments then point back to it instead of repeating the decisions.
