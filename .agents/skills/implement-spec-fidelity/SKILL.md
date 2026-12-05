---
name: implement-spec-fidelity
description: "Prototype fidelity for /implement-spec: keeps a spec's chosen prototype variants as the target look through briefing, review and PR. Use whenever running /implement-spec, before the first implementer brief."
---

A prototype is where a spec's look was decided. Ticket prose summarises it and loses detail, so every UI ticket is built against the chosen **variant's code**, not against the prose. **Fidelity** here means matching the variant's visual composition: layout, sizes, colours, shapes, the placement of elements, and the counts of repeated marks. Its code structure is free: rewrite it into the app's components, tokens and modules.

If the spec and its tickets name no prototype branch or design frame, this skill has nothing to do; carry on with `/implement-spec`.

## 1. Reference map (during step 1, before any implementer brief)

Write `fidelity.md` in the notes directory shared by every subagent (the one outside the repo). Give it one entry per UI ticket. When the spec links a **reference prototype** (from `wayfinder-reference-prototype`), its resolution comment is the source: its `branch@commit` and the files and symbols per screen fill each entry, and its screenshots are the frames.

Each entry holds:

- the prototype branch and the chosen variant;
- the exact files and symbols that render that variant (for example `CardsA`, `FicheA` in `src/ui/prototype-parcelles/variants.tsx`), read with `git show <branch>:<path>`;
- the frames under the design folder, if any.

Done when every UI ticket has its symbols listed, or is marked "no prototype". If a ticket's variant can't be traced to symbols, ask the user before you brief that ticket.

## 2. Implementer briefs (step 4)

Point each UI implementer at its `fidelity.md` entry and state the target:

- **Match the variant's composition. Rewrite its structure.**
- Where a shared component's look and the variant disagree, the variant wins on these screens. Give the shared component an opt-in option and leave its default alone.
- For generated visuals (seeded drawings, patterns), the tests pin the variant's parameters (counts, ranges, placement), not only determinism.
- The report lists every intentional **deviation** from the variant, with its reason.

## 3. Fidelity review (step 7)

Alongside `/code-review`, launch a **fidelity reviewer** (sizing: `standard` slot). Give it the integration diff and `fidelity.md`. It compares each variant with the shipped code element by element and reports **drift**: what is missing, what differs, and what was added. It quotes the variant line and the shipped line for each item. Hand its findings to the same step-7 fix-up implementer as the code review's findings.

## 4. Hand-over (step 8)

In the PR body and the final report:

- list the deviations that remain, and their reasons, so the user can accept or reject each one;
- ask for a device check of each reworked screen side by side with its prototype branch.
