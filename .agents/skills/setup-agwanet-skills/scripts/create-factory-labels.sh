#!/usr/bin/env bash
# Create the GitHub labels that trigger the software factory workflows.
#
# Usage: create-factory-labels.sh
#
# No workflow can create these labels, so they must exist before the factory
# runs. --force makes this idempotent: existing labels get their color and
# description updated.
#
# Keep in sync with the label list in the README's Software factory section.
set -euo pipefail

die() { echo "error: $*" >&2; exit 1; }

cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)"

command -v gh >/dev/null || die "gh not found. Install the GitHub CLI first."
gh repo view >/dev/null || die "$(pwd) is not a GitHub repo gh can access (check 'gh auth status')."

echo "Creating software factory labels in: $(gh repo view --json nameWithOwner -q .nameWithOwner)"

gh label create "agent:implement" --color 1D76DB --description "Hand this issue to the implementer agent" --force
gh label create "agent:review" --color 0052CC --description "Ask the review workflow to read this pull request" --force
gh label create "agent:explore" --color 7057FF --description "The factory explores this ticket" --force
gh label create "agent:implement-spec" --color 3E4B9E --description "Work this spec through the implement-spec queue" --force
gh label create "agent:in-progress" --color FBCA04 --description "An agent is working on this right now" --force
gh label create "agent:queued" --color FEF2C0 --description "Waiting for the implement-spec chain" --force
gh label create "agent:blocked" --color B60205 --description "An agent run failed here. Its comment says how to retry" --force
gh label create "needs-a-human" --color FF69B4 --description "The factory stopped here" --force

echo
echo "Done."
