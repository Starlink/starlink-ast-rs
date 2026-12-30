#!/bin/sh
# Copyright 2026 Association of Universities for Research in Astronomy (AURA)
# SPDX-License-Identifier: LGPL-3.0-or-later
#
# Runs towncrier on the news fragments of one of the packages the repository
# publishes: starlink-ast, starlink-ast-egui or js (the npm package).
# docs/news-fragments.md says how to write a fragment.
#
#   tools/news.sh preview <package> [<version>]
#       Print the notes that the package's fragments make.
#   tools/news.sh build <package> <version>
#       Put them at the top of the package's CHANGELOG.md, and remove the
#       fragments.
#   tools/news.sh check <base>
#       Fail if a fragment has a wrong name, or if the source of a package
#       differs from the branch point with <base>, such as origin/main, and no
#       fragment of the package does.
#
# It needs uv or pipx, either of which fetches towncrier.

set -eu

towncrier_version=26.9.0
packages="starlink-ast starlink-ast-egui js"

cd "$(dirname "$0")/.."

usage() {
  sed -n 's/^#   \(tools\/news.sh .*\)/usage: \1/p' "$0" >&2
  exit 2
}

# The directory of a package.
package_dir() {
  case $1 in
    starlink-ast | starlink-ast-egui) echo "crates/$1" ;;
    js) echo js ;;
    *)
      echo "news.sh: no package \"$1\"; the packages are: $packages" >&2
      return 1
      ;;
  esac
}

# The paths whose changes a user of a package can see.
package_sources() {
  case $1 in
    js) echo js/src crates/ast-js/src ;;
    *) echo "crates/$1/src" "crates/$1/build.rs" ;;
  esac
}

# towncrier build for the package $1 and the version $2, with the options that
# follow.
build() {
  package=$1 version=$2
  shift 2
  dir=$(package_dir "$package")
  if command -v uvx > /dev/null; then
    set -- uvx "towncrier@$towncrier_version" build "$@"
  else
    set -- pipx run --spec "towncrier==$towncrier_version" towncrier build "$@"
  fi
  "$@" --config towncrier.toml --dir "$dir" --name "$package" --version "$version"
}

# The files under the paths $2... that differ from the branch point with $1.
changed() {
  base=$1
  shift
  git diff --name-only --diff-filter=d "$base...HEAD" -- "$@"
}

check() {
  status=0
  for package in $packages; do
    dir=$(package_dir "$package")
    # towncrier refuses a name that has no type it knows.
    if ! out=$(build "$package" next --draft 2>&1); then
      echo "$package: $out" >&2
      status=1
      continue
    fi
    # shellcheck disable=SC2046  # the paths hold no spaces
    if [ -z "$(git diff --name-only "$1...HEAD" -- $(package_sources "$package"))" ]; then
      echo "$package: the source is unchanged"
    elif [ -n "$(changed "$1" "$dir/newsfragments" ":!$dir/newsfragments/README.md" ":!$dir/newsfragments/template.md")" ]; then
      echo "$package: has a news fragment"
    elif [ -n "$(changed "$1" "$dir/CHANGELOG.md")" ]; then
      echo "$package: has new release notes"
    else
      echo "$package: the source has changed and $dir/newsfragments/ has no new fragment (docs/news-fragments.md)" >&2
      status=1
    fi
  done
  return "$status"
}

case "${1-} $#" in
  "preview 2" | "preview 3") build "$2" "${3-next}" --draft ;;
  "build 3") build "$2" "$3" --yes ;;
  "check 2") check "$2" ;;
  *) usage ;;
esac
