#!/usr/bin/env bash
set -euo pipefail
[[ $RUN_ID =~ ^[0-9]+$ ]]
run=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$RUN_ID")
commit=$(jq -er --arg branch "$BRANCH" '
  select(.path == ".github/workflows/validate.yml" and .event == "push" and .head_branch == $branch and .conclusion == "success")
  | .head_sha | select(test("^[a-f0-9]{40}$"))
' <<< "$run")
test "$commit" = "${EXPECTED_SHA:-$GITHUB_SHA}"
version=$(gh api "repos/$GITHUB_REPOSITORY/contents/apps/desktop/tower-desktop/src-tauri/tauri.conf.json?ref=$commit" \
  --jq .content | base64 --decode | jq -er '.version | select(test("^[0-9]+\\.[0-9]+\\.[0-9]+$"))')
mkdir release
for arch in amd64 arm64; do
  gh run download "$RUN_ID" --repo "$GITHUB_REPOSITORY" \
    --name "admin-tower-linux-$arch-$commit" --dir "work/$arch"
  (
    cd "work/$arch"
    package="Admin-Tower_${version}_${arch}.deb"
    sha256sum --check SHA256SUMS
    test "$(cat SOURCE_COMMIT)" = "$commit"
    test "$(dpkg-deb --field "$package" Version)" = "$version"
    test "$(dpkg-deb --field "$package" Architecture)" = "$arch"
    gh attestation verify "$package" --repo "$GITHUB_REPOSITORY" \
      --signer-workflow "$GITHUB_REPOSITORY/.github/workflows/validate.yml" \
      --source-digest "$commit" --source-ref "refs/heads/$BRANCH"
    sbom="${package%.deb}.cdx.json"
    gh attestation verify "$sbom" --repo "$GITHUB_REPOSITORY" \
      --signer-workflow "$GITHUB_REPOSITORY/.github/workflows/validate.yml" \
      --source-digest "$commit" --source-ref "refs/heads/$BRANCH"
    python3 "$GITHUB_WORKSPACE/.github/scripts/installer-sbom.py" "$package" "$commit" --verify
    mv -- "$package" "$sbom" ../../release/
  )
done
(
  cd release
  printf '%s\n' "$commit" > SOURCE_COMMIT
  sha256sum ./*.deb ./*.cdx.json SOURCE_COMMIT > SHA256SUMS
)
TAG="v$version"
COMMIT="$commit"
base="$GITHUB_SERVER_URL/$GITHUB_REPOSITORY"
gh api "repos/$GITHUB_REPOSITORY/contents/docs/release-notes-${TAG#v}.md?ref=$COMMIT" \
  --jq .content | base64 --decode > template.md
test -s template.md
{
  printf 'Source [%s](%s/commit/%s)\n\n' "$COMMIT" "$base" "$COMMIT"
  printf '[Native builds, installer lifecycle and provenance](%s/actions/runs/%s) · ' "$base" "$RUN_ID"
  printf '[Support matrix](%s/blob/%s/docs/release-support.md)\n\n' "$base" "$COMMIT"
  printf '### SHA-256\n\n```text\n'
  cat release/SHA256SUMS
  printf '```\n\n'
  sed "s/REVIEWED_MAIN_SHA/$COMMIT/g" template.md
} > release-notes.md

test -s release-notes.md
! grep -q REVIEWED_MAIN_SHA release-notes.md || exit 1
(cd release && sha256sum --check SHA256SUMS)
printf 'tag=%s\ncommit=%s\n' "$TAG" "$COMMIT" >> "$GITHUB_OUTPUT"
