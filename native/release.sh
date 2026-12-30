#!/bin/bash
# Puts the installer into a draft release on GitHub: bash native/release.sh installer.exe
# The version comes from Cargo.toml. A release that is already published is never touched.
# With DRY=1 it only says what it would do.
set -e
file=$(realpath "$1" 2>/dev/null) && [ -f "$file" ] || { echo "No installer: $1"; exit 1; }
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tag=v$version
[[ $(basename "$file") = *-$version.exe ]] || { echo "$(basename "$file") is not version $version"; exit 1; }
repo=${GITHUB_REPOSITORY:?} commit=${GITHUB_SHA:?}
run() { if [ -n "$DRY" ]; then printf '%q ' "$@"; echo; else "$@"; fi; }
# A question that GitHub does not answer must not look like "there is no release yet".
all=$(gh api "repos/$repo/releases?per_page=100" --jq '.[] | "\(.tag_name) \(if .draft then "draft" else "out" end)"')
state=$(awk -v t="$tag" '$1 == t { print $2; exit }' <<<"$all")
notes=$(mktemp)
node release-notes.mjs > "$notes"
# The last line, which GitHub does not show, tells later whether somebody changed the text by hand.
sum() { tr -d '\r' | sed -e '/^<!-- made by release.sh/d' -e 's/[[:space:]]*$//' | sed '/^$/d' | sha256sum | cut -c1-16; }
printf '\n<!-- made by release.sh %s -->\n' "$(sum < "$notes")" >> "$notes"
early=()
[[ $version = *-* ]] && early=(--prerelease)
case "$state" in
  out) echo "$tag is already published. Raise the version in native/Cargo.toml to make the next one." ;;
  draft)
    run gh release upload "$tag" "$file" --clobber --repo "$repo"
    # An installer that had another name must not stay beside it.
    gh api "repos/$repo/releases?per_page=100" --jq ".[] | select(.tag_name == \"$tag\") | .assets[].name" | while read -r a; do
      [ "$a" = "$(basename "$file")" ] || run gh release delete-asset "$tag" "$a" --yes --repo "$repo"
    done
    # The tag is made when the draft is published. It has to name the source that this installer was built from.
    old=$(gh api "repos/$repo/releases?per_page=100" --jq ".[] | select(.tag_name == \"$tag\") | .body")
    text=()
    now=$(sum <<<"$old")
    # The draft of 2.0.0-beta.1 was made before there was such a line. This is its text.
    if [[ $old = *"<!-- made by release.sh $now -->"* || $now = 3aeafb3d51947193 ]]; then
      text=(--notes-file "$notes")
    else
      echo "The text of the draft was changed by hand, so it stays as it is."
    fi
    run gh release edit "$tag" --draft --target "$commit" "${text[@]}" --repo "$repo"
    ;;
  *) run gh release create "$tag" "$file" --draft "${early[@]}" --target "$commit" --title "Motion Picture Pro $version" --notes-file "$notes" --repo "$repo" ;;
esac
