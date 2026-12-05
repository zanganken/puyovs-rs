# Subagent sizing

Per-user bindings read by `implement-spec-sizing`. Gitignored; regenerate with `/setup-agwanet-skills`.

- **Agent:** Claude Code
- **Subagent type:** `general-purpose` (has the Write tool the steps need)
- **Ceiling:** `opus` / `high`. Excluded: model `fable`; effort `xhigh`, `max`.

| Slot        | Model    | Effort   |
| ----------- | -------- | -------- |
| exploration | `sonnet` | `medium` |
| merger      | `sonnet` | `medium` |
| light       | `haiku`  | `low`    |
| standard    | `sonnet` | `medium` |
| heavy       | `opus`   | `high`   |
