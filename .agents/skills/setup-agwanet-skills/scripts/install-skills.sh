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

# Relative links in installed skills that don't resolve in this repo, as
# "<skill file> -> <link>". Third-party skills can point at files that only
# exist in their own repo. Known ones are listed here with what covers them.
KNOWN_UNRESOLVED_LINKS=(
  # A file the skill itself creates in the target repo.
  "setup-ts-deep-modules/SKILL.md -> ./src/packages/README.md"
  # openclaw-only files: test-audit-local gives their stand-ins.
  "test-audit/SKILL.md -> ../../../docs/help/testing/writing-tests.md"
  "test-audit/SKILL.md -> ../openclaw-testing/SKILL.md#proof-policy"
  "test-audit/SKILL.md -> ../../../docs/reference/pull-request-review-flow.md#local-review-before-a-pr"
  "test-audit/references/audit.md -> ../../openclaw-testing/SKILL.md#proof-policy"
)

echo
echo "==> Checking links in installed skills"
unresolved="$(node -e '
  const fs = require("fs"), path = require("path");
  const root = ".agents/skills";
  const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(path.join(d, e.name)) : e.name.endsWith(".md") ? [path.join(d, e.name)] : []);
  for (const file of walk(root)) {
    const text = fs.readFileSync(file, "utf8").replace(/```[\s\S]*?```/g, "");
    for (const [, link] of text.matchAll(/\]\(([^)\s]+)\)/g)) {
      if (/^(https?:|mailto:|#)/.test(link)) continue;
      const target = path.resolve(path.dirname(file), link.split("#")[0]);
      if (!fs.existsSync(target)) console.log(`${path.relative(root, file)} -> ${link}`);
    }
  }
')"
unknown="$(grep -vxF -f <(printf '%s\n' "${KNOWN_UNRESOLVED_LINKS[@]}") <<<"$unresolved" || true)"
if [[ -n "$unknown" ]]; then
  echo "warning: these skill links point at files that don't exist in this repo:"
  echo "$unknown" | sed 's/^/  /'
  echo "A third-party skill may now link to files from its own repo. Give them stand-ins in an agwanet companion skill (like test-audit-local), then list them in KNOWN_UNRESOLVED_LINKS."
else
  echo "All links resolve, or are known."
fi

echo
echo "Done."
