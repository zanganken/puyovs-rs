---
name: wayfinder-reference-prototype
description: "Reference prototype for /wayfinder: one final prototype holding every chosen variant and state of a map, linked by the map's destination as its target look. Use whenever running /wayfinder on a map that has, or is about to get, a wayfinder:prototype ticket."
---

A map's prototype tickets each settle one slice of the look or behaviour, on their own branch, with the unchosen variants still beside the chosen one. Grilling tickets add states that no prototype shows. The **reference prototype** gathers all of it into one artifact: the chosen variants only, every state the map decided, checked on a device. The map's destination (a spec, a triage, any other hand-off) points at it as its target look. Downstream, `implement-spec-fidelity` builds against it.

If the map has no `wayfinder:prototype` ticket, this skill has nothing to do; carry on with `/wayfinder`.

## 1. Open the ticket (the session that creates or closes the map's first prototype ticket)

Create it as a child of the map, labelled `wayfinder:prototype`, titled `Prototype: the reference <subject> for the <destination>`:

```markdown
## Question

What exactly does <subject> look and behave like, as one prototype the <destination> can link as its target look?

Built from:
- <closed prototype ticket, by name>: <chosen variant, one line>. Branch `prototype/<n>-<slug>`.
- <closed grilling or other ticket that decided a state or behaviour, by name>: <the states it adds>.

Build one prototype on top of the latest chosen prototype branch:
- The chosen variants only, as the defaults; remove the switches for options that weren't chosen.
- An on-screen switcher (Expo Router search param) for every state listed above.
- Check it on a device; save one screenshot per state under `docs/design/prototype/<this ticket's number>/`.

Resolved when the user confirms on the device that it matches what they want built.
```

Fill "Built from" from the resolution comments of the closed tickets. Then:

- Wire every other open ticket on the map as a blocker of it. It is the map's **last ticket**.
- Add one line to the map's **Notes**: `Reference prototype: <ticket, by name>. The destination links it as its target look.`

Done when the ticket exists, every other open ticket blocks it, and the Notes line is on the map.

## 2. Keep it last (every later session that adds tickets)

Every ticket created on the map from now on also blocks the reference prototype. Every ticket closed from now on that decides a state or a variant adds a "Built from" line to its body. If a patch of **Not yet specified** would change what the prototype shows, graduate it before the reference prototype is worked.

## 3. Resolve it

Work it as a prototype ticket: call the Skill tool with "prototype", using the ticket body as the brief. Completion is the user's confirmation on the device. The agent can't stand in for it.

The resolution comment feeds `implement-spec-fidelity` directly: its reference map is built from this comment. So the comment names:

- the branch and the commit;
- per screen, the files and the symbols that render it;
- the screenshots folder, one file per state;
- every adjustment made during the device check.

## 4. Hand off

When the map reaches its destination, the artifact links the reference prototype as its target look: the ticket, `branch@commit`, and the screenshots folder. For a spec, put that link next to each UI ticket's acceptance criteria, with the screen it covers, so `implement-spec-fidelity` maps every UI ticket to the comment's symbols without asking.
