#!/bin/bash
# Prints one version's section of CHANGELOG.md, without its heading, for the
# GitHub release body. Fails when the section is missing or empty, or uses
# an em dash (AGENTS.md: none in release notes).
set -euo pipefail
version="$1"
changelog="${2:-CHANGELOG.md}"

notes="$(awk -v v="$version" '
  /^## / { if (found) exit; split($0, h, " "); if (h[2] == v) { found = 1; next } }
  found { print }
' "$changelog")"

# GitHub release bodies keep single line breaks, so join wrapped lines:
# a line that starts no list item or heading continues the one above.
notes="$(printf '%s\n' "$notes" | awk '
  /^$/ { if (have) print line; have = 0; print; next }
  have && !/^ *- / && !/^#/ && line !~ /^#/ { sub(/^ +/, ""); line = line " " $0; next }
  { if (have) print line; line = $0; have = 1 }
  END { if (have) print line }
')"

# Trim leading and trailing blank lines.
notes="$(printf '%s\n' "$notes" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')"

if [ -z "$notes" ]; then
  echo "CHANGELOG.md has no notes for $version; add a '## $version (date)' section" >&2
  exit 1
fi
if printf '%s' "$notes" | grep -q '—'; then
  echo "CHANGELOG.md notes for $version contain an em dash" >&2
  exit 1
fi
printf '%s\n' "$notes"
