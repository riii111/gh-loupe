#!/usr/bin/env bash

set -euo pipefail

usage() {
  cat <<'EOF'
Usage: ./install.sh [--binary-root DIR] [--skill-root DIR]

  --binary-root DIR  Install gh-loupe to DIR/bin/gh-loupe (default: $HOME/.cargo)
  --skill-root DIR   Install the Skill to DIR/gh-loupe (default: $HOME/.codex/skills)
EOF
}

binary_root="${HOME:?HOME must be set}/.cargo"
skill_root="$HOME/.codex/skills"

while (($# > 0)); do
  case "$1" in
    --binary-root)
      (($# >= 2)) || { printf '%s\n' 'error: --binary-root requires a directory' >&2; exit 2; }
      binary_root=$2
      shift 2
      ;;
    --skill-root)
      (($# >= 2)) || { printf '%s\n' 'error: --skill-root requires a directory' >&2; exit 2; }
      skill_root=$2
      shift 2
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      printf 'error: unknown argument: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

checked_pwd() {
  local directory
  # コマンド置換がパス末尾の改行まで取り除くため、出力の終端を固定する。
  directory=$(/bin/pwd -P && printf .) || return 1
  directory=${directory%$'\n.'}
  if [[ "$directory" == *$'\n'* ]]; then
    printf 'error: directory contains a newline: %q\n' "$directory" >&2
    return 1
  fi
  printf '%s\n' "$directory"
}

script_dir=.
if [[ "$0" == */* ]]; then
  script_dir=${0%/*}
fi
repository=$(CDPATH='' cd -P -- "${script_dir:-/}" && checked_pwd)
skill_source="$repository/skills/gh-loupe"
[[ -f "$skill_source/SKILL.md" ]] || { printf '%s\n' 'error: bundled gh-loupe Skill is missing' >&2; exit 1; }
[[ -f "$skill_source/VERSION" ]] || { printf '%s\n' 'error: bundled gh-loupe Skill version is missing' >&2; exit 1; }

package_version=$(awk '
  /^\[workspace\.package\]$/ { in_workspace_package = 1; next }
  /^\[/ { in_workspace_package = 0 }
  in_workspace_package && /^version = "/ {
    version = $0
    sub(/^version = "/, "", version)
    sub(/".*$/, "", version)
    print version
    exit
  }
' "$repository/Cargo.toml")
skill_version=$(sed -n '1p' "$skill_source/VERSION")

[[ -n "$package_version" ]] || { printf '%s\n' 'error: Cargo package version could not be read' >&2; exit 1; }
[[ "$skill_version" == "$package_version" ]] || {
  printf 'error: Skill version %s does not match Cargo package version %s\n' \
    "${skill_version:-<missing>}" "$package_version" >&2
  exit 1
}

physical_directory() {
  local path=$1 part
  local -a parts
  [[ -n "$path" && "$path" != *$'\n'* ]] || { printf 'error: invalid directory: %s\n' "$path" >&2; return 1; }
  IFS=/ read -r -a parts <<< "$path"
  if [[ "$path" == /* ]]; then
    path=/
  else
    path=$(checked_pwd) || return 1
  fi
  for part in "${parts[@]}"; do
    case "$part" in
      ''|.) continue ;;
      ..) path=${path%/*} ;;
      *)
        path="${path%/}/$part"
        if [[ -e "$path" || -L "$path" ]]; then
          cd -P -- "$path" || return 1
          path=$(checked_pwd) || return 1
        fi
        ;;
    esac
  done
  printf '%s\n' "${path:-/}"
}

overlaps_skill() (
  local ancestor=$skill_root alternate
  # 未作成部分の大小文字を区別するかは、既存の親で確かめる。
  while [[ -n "$ancestor" && "$ancestor" != / ]]; do
    if [[ -d "$ancestor" ]]; then
      alternate=$(printf '%s' "${ancestor##*/}" | LC_ALL=C tr 'a-zA-Z' 'A-Za-z')
      if [[ "$alternate" != "${ancestor##*/}" ]]; then
        if [[ "$ancestor" -ef "${ancestor%/*}/$alternate" ]]; then
          shopt -s nocasematch
        fi
        break
      fi
    fi
    ancestor=${ancestor%/*}
  done
  [[ "$1/" == "$skill_destination/"* || "$skill_destination/" == "$1/"* ]]
)

is_installed_skill() {
  [[ -f "$1" && ! -L "$1" ]] && awk '
    NR == 1 { if ($0 != "---") exit 1; next }
    /^---$/ { closed = 1; exit }
    /^name:/ { names++; matches = ($0 ~ /^name:[[:blank:]]+gh-loupe[[:blank:]]*$/) }
    END { exit !(closed && names == 1 && matches) }
  ' "$1"
}

binary_root=$(physical_directory "$binary_root")
binary_dir=$(physical_directory "${binary_root%/}/bin")
skill_root=$(physical_directory "$skill_root")
binary_destination="${binary_dir%/}/gh-loupe"
skill_destination="${skill_root%/}/gh-loupe"

if overlaps_skill "$repository"; then
  printf 'error: Skill destination %s overlaps repository %s\n' "$skill_destination" "$repository" >&2
  exit 1
fi
if overlaps_skill "$binary_destination"; then
  printf 'error: Skill destination %s overlaps binary destination %s\n' "$skill_destination" "$binary_destination" >&2
  exit 1
fi
if [[ -e "$skill_destination" && ! -L "$skill_destination" ]] && ! is_installed_skill "$skill_destination/SKILL.md"; then
  printf 'error: cannot replace %s with %s: unrecognized Skill\n' "$skill_destination" "$skill_source" >&2
  exit 1
fi

if [[ -d "$binary_destination" ]]; then
  printf 'error: binary destination is a directory: %s\n' "$binary_destination" >&2
  exit 1
fi

mkdir -p -- "$binary_dir" "$skill_root"
# 作成前の文字列比較で検出できない別表記に備え、実体でも確認する。
ancestor=$binary_dir
while [[ -n "$ancestor" ]]; do
  if [[ "$ancestor" -ef "$skill_destination" || "$binary_dir" -ef "$skill_root" ]]; then
    printf 'error: Skill destination %s overlaps binary destination %s\n' "$skill_destination" "$binary_destination" >&2
    exit 1
  fi
  ancestor=${ancestor%/*}
done
printf 'Binary destination: %s\n' "$binary_destination"
printf 'Skill destination: %s\n' "$skill_destination"

cargo_work=
binary_work=
skill_work=

cleanup() {
  status=$?
  trap - EXIT
  set +e
  cleanup_failed=0

  if [[ -n "$cargo_work" ]] && ! rm -rf -- "$cargo_work"; then
    printf 'error: could not remove temporary directory %s\n' "$cargo_work" >&2
    cleanup_failed=1
  fi
  if [[ -n "$binary_work" ]] && ! rm -rf -- "$binary_work"; then
    printf 'error: could not remove temporary directory %s\n' "$binary_work" >&2
    cleanup_failed=1
  fi
  if [[ -n "$skill_work" ]] && ! rm -rf -- "$skill_work"; then
    printf 'error: could not remove temporary directory %s\n' "$skill_work" >&2
    cleanup_failed=1
  fi
  if ((cleanup_failed == 1 && status == 0)); then
    status=1
  fi
  exit "$status"
}
trap cleanup EXIT

cargo_work=$(mktemp -d "${TMPDIR:-/tmp}/gh-loupe-cargo.XXXXXX")
binary_work=$(mktemp -d "$binary_dir/.gh-loupe.install.XXXXXX")
skill_work=$(mktemp -d "$skill_root/.gh-loupe.install.XXXXXX")

cargo_command=${CARGO:-cargo}
CARGO_TARGET_DIR="$cargo_work/target" "$cargo_command" install \
  --path "$repository" \
  --locked \
  --force \
  --root "$cargo_work/root" \
  --quiet

install -m 755 "$cargo_work/root/bin/gh-loupe" "$binary_work/gh-loupe"
mkdir "$skill_work/gh-loupe"
cp -R "$skill_source/." "$skill_work/gh-loupe/"

staged_version=$("$binary_work/gh-loupe" --version)
[[ "$staged_version" == "gh-loupe $package_version" ]] || {
  printf 'error: staged binary version is %s, expected gh-loupe %s\n' "$staged_version" "$package_version" >&2
  exit 1
}
diff -qr "$skill_source" "$skill_work/gh-loupe" >/dev/null

mv -- "$binary_work/gh-loupe" "$binary_destination"
rm -rf -- "$skill_destination"
mv -- "$skill_work/gh-loupe" "$skill_destination"
printf 'Installed gh-loupe %s and its bundled Skill.\n' "$package_version"
