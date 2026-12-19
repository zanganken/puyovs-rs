---
name: setup-agwanet-skills
description: "Install Matt Pocock's skills and the agwanet custom skills into the current repo, configure the repo for Matt Pocock's skills (via setup-matt-pocock-skills: issue tracker, triage labels, domain docs), create the software factory labels, then configure per-user settings: subagent model/effort bindings in docs/agents/subagent-sizing.md."
disable-model-invocation: true
---

# Setup agwanet skills

First install the skills into the current repo and configure it for Matt Pocock's skills, then write the per-user **bindings** that `implement-spec-sizing` reads: which subagent type, model, and effort fill each slot, and the ceiling. They depend on the agent the user runs, so the file is gitignored and every user generates their own.

Install, explore, recommend, confirm with the user, then write.

## 0. Install skills

From the repo root, run the bundled installer (path relative to this skill's folder):

```bash
bash scripts/install-skills.sh <agent>
```

- `<agent>` is the `skills` CLI name of your harness (`claude-code` for Claude Code). Omit it if you can't tell; skills still land in `.agents/skills/`.
- It installs Matt Pocock's skills, openclaw's `test-audit`, and the agwanet custom skills (from the private `agwanet/matt-pocock-workflow` repo, using the user's git or `gh` auth) into `.agents/skills/`, and symlinks them into the agent's folder (`.claude/skills/` for Claude Code).
- Show the user the result.
- If it warns about skill links that don't resolve, show the user the list: a third-party skill now points at files from its own repo, and those links need stand-ins in an agwanet companion skill, like `test-audit-local`. Carry on with the setup.
- It refuses to run in the `agwanet/matt-pocock-workflow` source repo (marked by `.agwanet-skills-source`). That repo must only hold the custom skills. If you're in it, stop and tell the user to run this skill in a target repo.
- If it fails (missing `npx`, no access to the private repo, no network), stop and report the error. Don't continue on a partial install.

Then continue with step 1 in this same session.

## 1. Configure the repo for Matt Pocock's skills

Matt Pocock's skills need per-repo configuration in `docs/agents/`: where issues are tracked, the triage label names, and the domain docs layout. Their own setup skill, `setup-matt-pocock-skills`, can only be started by the user (`disable-model-invocation: true`), so don't try to invoke it. Read `.agents/skills/setup-matt-pocock-skills/SKILL.md` (installed in step 0) and follow its process here, in this session. Resolve its relative links (the seed templates) from that skill's folder. Its process is the source of truth: don't skip or reorder its sections.

- If `docs/agents/` already holds its output (`issue-tracker.md`, `triage-labels.md`, `domain.md`), summarise what's there and ask the user whether to redo this step or skip it. `subagent-sizing.md` is ours (steps 3–6), not its output.
- On GitHub or GitLab, it creates the missing triage labels in the tracker. Tell the user which labels it will create before running the command.
- It writes its own `## Agent skills` block in `CLAUDE.md` or `AGENTS.md`. Leave that block alone in step 7, which only manages `## Agwanet skills`.
- Invoke the `issue-tracker-merge-pr` skill before showing the draft of `docs/agents/issue-tracker.md`, and on the skip branch too.

Then continue with step 2.

## 2. Create the software factory labels

The software factory workflows are triggered by labels that no workflow can create, so they must exist in the repo before the factory runs.

- Only on GitHub (the issue tracker recorded in `docs/agents/issue-tracker.md` in step 1). Otherwise, skip this step and tell the user why.
- Before running, tell the user it will create these labels, and that existing labels with the same name get their color and description overwritten: `agent:implement`, `agent:review`, `agent:explore`, `agent:implement-spec`, `agent:in-progress`, `agent:queued`, `agent:blocked`, `needs-a-human`.
- From the repo root, run the bundled script (path relative to this skill's folder):

  ```bash
  bash scripts/create-factory-labels.sh
  ```

- It is idempotent, so re-running is safe.
- If it fails (missing `gh`, not authenticated, no access to the repo), report the error and continue: the next steps don't depend on it.

Then continue with step 3.

## 3. Explore

- Identify which agent harness you are running in.
- Read the valid subagent types, model values, and effort values from the schema of your **own** subagent-launching tool. That schema is the source of truth; your memory of model names is stale.
- If `docs/agents/subagent-sizing.md` exists, its values are the defaults.
- Check whether `.gitignore` lists `docs/agents/subagent-sizing.md`.

## 4. Recommend

Fill every slot (`exploration`, `merger`, `light`, `standard`, `heavy`) and the ceiling, using only values the schema offers:

- `light` → `standard` → `heavy`: cheapest → strongest model, with effort rising alongside.
- `exploration` and `merger`: the `standard` model at moderate effort.
- Ceiling: the `heavy` binding. List every model or effort above it (premium or preview tiers) as excluded.
- Subagent type: one that can write files.
- If the harness cannot set model or effort per subagent, write `inherit` in that column.

[subagent-sizing.md](./subagent-sizing.md) is the seed template and the worked Claude Code example.

## 5. Confirm

Show the draft file. Let the user edit it, then go on.

## 6. Write

- Write `docs/agents/subagent-sizing.md`.
- If `.gitignore` lacks it, append `docs/agents/subagent-sizing.md` under an `# agent per-user config` comment.

## 7. Wire the pointer

Pick the file to edit: `CLAUDE.md` if it exists, else `AGENTS.md`, else ask the user which to create.

Make sure it has exactly this block, updating an existing `## Agwanet skills` block in place:

```markdown
## Agwanet skills

- When running `/implement-spec`, invoke the `implement-spec-sizing` skill first and follow it for every subagent launched.
- When running `/implement-spec`, invoke the `implement-spec-fidelity` skill before the first implementer brief and follow it through to the PR.
- When running `/implement-spec`, invoke the `implement-spec-progress` skill when creating the integration branch and follow it through to the hand-over.
- When running `/wayfinder` on a map that has, or is about to get, a `wayfinder:prototype` ticket, invoke the `wayfinder-reference-prototype` skill and follow it to the hand-off.
- When running `/setup-matt-pocock-skills`, invoke the `issue-tracker-merge-pr` skill before showing the draft of `docs/agents/issue-tracker.md`.
- When using the `test-audit` skill, invoke the `test-audit-local` skill and use its stand-ins for test-audit's openclaw links and commands.
```

If any instruction already appears elsewhere in the file, move it into the block so the file holds one copy. The block is committed and identical for every user.

## 8. Done

Tell the user that Matt Pocock's skills now read their configuration from `docs/agents/` (issue tracker, triage labels, domain docs), whether the software factory labels were created (or why they were skipped), that `implement-spec-sizing` now reads `docs/agents/subagent-sizing.md`, and that they can edit these files directly or re-run this skill.
