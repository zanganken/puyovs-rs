#!/usr/bin/env bash
# Install Matt Pocock's skills, openclaw's skills, and the agwanet custom skills
# into the current repository.
#
# Usage: install-skills.sh [agent...]   e.g. install-skills.sh claude-code
#
# Skills are installed once into .agents/skills/ (the `universal` target) and
# symlinked into each given agent's directory (claude-code -> .claude/skills/).
set -euo pipefail

AGWANET_REPO="agwanet/matt-pocock-workflow"
MATT_REPO="https://github.com/mattpocock/skills"
OPENCLAW_REPO="https://github.com/openclaw/openclaw"

# Keep in sync with the "Install skills" block in the agwanet README.
MATT_SKILLS=(
  ask-matt code-review codebase-design diagnosing-bugs domain-modeling grill-me
  grill-with-docs grilling handoff implement implement-spec
  improve-codebase-architecture pr prototype research retro
  setup-matt-pocock-skills setup-pre-commit setup-ts-deep-modules tdd teach
  to-spec to-tickets triage wayfinder wizard writing-for-agents
)

# Keep in sync with the openclaw line in the agwanet README.
OPENCLAW_SKILLS=(test-audit)

# All skills under .agents/skills/ in the agwanet repo.
AGWANET_SKILLS=('*')

die() { echo "error: $*" >&2; exit 1; }

AGENT_ARGS=(-a universal "$@")

cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)"

# The agwanet source repo must only contain its custom skills: anything in its
# .agents/skills/ gets installed into every other repo.
if [[ -e .agwanet-skills-source ]]; then
  die "$(pwd) is the $AGWANET_REPO source repo. Don't install skills here; run this in a target repo."
fi

echo "Installing skills into: $(pwd)"

command -v npx >/dev/null || die "npx not found. Install Node.js first."

install() {
  local label="$1" repo="$2"
  shift 2
  echo
  echo "==> Installing $label skills"
  npx -y skills add "$repo" --skill "$@" -y "${AGENT_ARGS[@]}"
}

install "Matt Pocock" "$MATT_REPO" "${MATT_SKILLS[@]}"
install "openclaw" "$OPENCLAW_REPO" "${OPENCLAW_SKILLS[@]}"

# Private repo: the skills CLI authenticates via git credentials, gh, or SSH.
install "agwanet" "$AGWANET_REPO" "${AGWANET_SKILLS[@]}"

echo
echo "Done."
