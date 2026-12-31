#!/usr/bin/env bash
# Publiceert het gebouwde installatiebestand als release op GitHub.
# Gebruik: publish-release.sh <map met YeluFilm-Setup-<versie>.exe>
# Bestaat de release van deze versie al, dan gebeurt er niets, behalve bij een versielabel:
# dan komt het installatiebestand erbij.
set -euo pipefail

setup=$(find "$1" -maxdepth 1 -name 'YeluFilm-Setup-*.exe' -print -quit)
[ -n "$setup" ] || { echo "Geen installatiebestand in $1" >&2; exit 1; }
version=$(basename "$setup" .exe)
version=${version#YeluFilm-Setup-}
tag="v$version"

if [ "${GITHUB_REF_TYPE:-branch}" = tag ] && [ "$GITHUB_REF_NAME" != "$tag" ]; then
  echo "Versielabel $GITHUB_REF_NAME hoort niet bij versie $version" >&2
  exit 1
fi

# Leeg: geen release. true: een concept, zoals na een afgebroken run. false: al gepubliceerd.
draft=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases" --jq ".[] | select(.tag_name == \"$tag\") | .draft" | head -n 1)

case "$draft" in
  '')
    notes="packaging/release-notes/$version.md"
    if [ -f "$notes" ]; then text=(--notes-file "$notes"); else text=(--generate-notes); fi
    # gh plaatst eerst het bestand en maakt de release daarna pas openbaar.
    gh release create "$tag" "$setup" --target "$GITHUB_SHA" --title "YeluFilm $version" "${text[@]}"
    ;;
  true)
    gh release upload "$tag" "$setup" --clobber
    gh release edit "$tag" --draft=false
    ;;
  *)
    if [ "${GITHUB_REF_TYPE:-branch}" = tag ]; then
      gh release upload "$tag" "$setup" --clobber
    else
      echo "Versie $version is al gepubliceerd."
    fi
    ;;
esac
