---
name: test-audit-local
description: "Local stand-ins for the openclaw files and commands the test-audit skill points at. Use whenever test-audit is in use: writing, changing, reviewing or auditing tests."
---

`test-audit` comes from the openclaw repo, and some of its links and commands exist only there. Wherever `test-audit` names one of them, use its **stand-in** below. The rest of `test-audit` applies as written.

## Links

| `test-audit` points at | Stand-in |
|---|---|
| boundary and cost guide (`docs/help/testing/writing-tests.md`) | the `tdd` skill, plus the testing rules in `AGENTS.md` / `CLAUDE.md` |
| proof policy (`openclaw-testing/SKILL.md#proof-policy`) | [Proof](#proof) below |
| local review route (`docs/reference/pull-request-review-flow.md`) | the `code-review` skill, on the commits you made |

## Proof

Use the repo's own test, typecheck and lint commands, as `AGENTS.md` / `CLAUDE.md` names them (else the `package.json` scripts or the build tool's equivalent):

1. Run each touched test file on its own, plus the tests of the module it covers.
2. Typecheck and lint.
3. Run the full suite before reporting the work done.

Proof the local machine can't give (other platforms, devices, release builds) belongs to CI: name it as pending in the report.

## Commands

| `test-audit` says | Stand-in |
|---|---|
| preserve active Vitest checkouts / never edit during a Vitest run | wait for any running test process to finish before editing the files it reads |
| `node scripts/check-changed.mjs`, "changed checks" | [Proof](#proof) steps 1–2 on the changed files |
| `pnpm deadcode:dependencies`, `deadcode:unused-files`, `deadcode:exports` | the repo's unused-code check if it has one; otherwise search for every helper, fixture and export the deleted tests used, and delete the ones left with no caller |
| "native maintainer workflow" for commit/push/land | the conventions in `docs/agents/issue-tracker.md` |

Done when every link and command from `test-audit` you acted on went through its stand-in.
