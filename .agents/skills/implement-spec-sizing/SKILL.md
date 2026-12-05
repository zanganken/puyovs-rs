---
name: implement-spec-sizing
description: "Model and effort policy for every subagent /implement-spec launches. Use whenever running /implement-spec, before launching any exploration, implementer, or merger subagent."
---

Your model and effort **bindings** live in `docs/agents/subagent-sizing.md` (per user, gitignored). Read it before launching anything. If it is missing, set it up first: read `../setup-agwanet-skills/SKILL.md` (relative to this skill's folder), follow it to completion, then return here.

On every subagent `/implement-spec` launches, pass the subagent type, model, and effort from the bindings explicitly. Stay at or below the ceiling whatever the ticket, and only use values the bindings list.

## Fixed roles

- **Exploration subagent** (step 2): `exploration` slot.
- **Merger subagent** (step 5): `merger` slot. Tell it to report ambiguous conflicts back rather than guess.

## Implementer subagents (step 4 and the step-7 fix-up)

Pick a tier per ticket:

- `light`: mechanical tickets. Config, renames, wiring an existing pattern.
- `standard`: the default. A typical, well-specified tracer-bullet ticket.
- `heavy`: cross-module design, tricky state or concurrency, unclear seams, the step-7 code-review fix-up, or a retry after an implementer failed.

When unsure, go one tier up, capped at the ceiling.

## Visibility

When launching each subagent, state its slot, model, effort, and a one-line reason.
