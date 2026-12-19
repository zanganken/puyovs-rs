# AGENTS.md

## Agent skills

### Issue tracker

Issues are tracked in GitHub Issues for zanganken/puyovs-rs via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five-role vocabulary (needs-triage, needs-info, ready-for-agent, ready-for-human, wontfix). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.

## Agwanet skills

- When running `/implement-spec`, invoke the `implement-spec-sizing` skill first and follow it for every subagent launched.
- When running `/implement-spec`, invoke the `implement-spec-fidelity` skill before the first implementer brief and follow it through to the PR.
- When running `/implement-spec`, invoke the `implement-spec-progress` skill when creating the integration branch and follow it through to the hand-over.
- When running `/wayfinder` on a map that has, or is about to get, a `wayfinder:prototype` ticket, invoke the `wayfinder-reference-prototype` skill and follow it to the hand-off.
- When running `/setup-matt-pocock-skills`, invoke the `issue-tracker-merge-pr` skill before showing the draft of `docs/agents/issue-tracker.md`.
- When using the `test-audit` skill, invoke the `test-audit-local` skill and use its stand-ins for test-audit's openclaw links and commands.
