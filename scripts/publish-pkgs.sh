#!/usr/bin/env bash
# Đưa gói Linux của một bản phát hành lên kho chung https://pkg.ohmyoops.org (pacman + apt + dnf).
# Dùng chung script kho của vgo (packaging/publish-repo.sh ký GPG, packaging/sync-r2.sh đẩy R2).
#
#   scripts/publish-pkgs.sh vX.Y.Z [--dry-run]
#
# Cần: dist/vX.Y.Z/AutoSync-vX.Y.Z-linux-x86_64.{deb,rpm} (scripts/release.sh tạo ra), makepkg,
# podman/docker, khoá GPG "oh-my-oops packages", ~/.config/oh-my-oops/r2.env.
# OMO_PACKAGING trỏ tới thư mục packaging/ của vgo (mặc định ~/Projects/vgo/packaging).
#   --dry-run  dựng gói + cài thử trong container + dựng thử kho vào thư mục tạm; không đẩy gì
set -euo pipefail

NEW=${1:?vX.Y.Z}
DRY=0; [[ ${2:-} == --dry-run ]] && DRY=1
NUM=${NEW#v}
cd "$(git rev-parse --show-toplevel)"
OMO=${OMO_PACKAGING:-$HOME/Projects/vgo/packaging}
CT=$(command -v podman || command -v docker)
OUT=dist/$NEW
DEB=$OUT/AutoSync-$NEW-linux-x86_64.deb
RPM=$OUT/AutoSync-$NEW-linux-x86_64.rpm
PKGS=$OUT/pkgs

ok()   { echo -e "\033[0;32m✓\033[0m $*"; }
fail() { echo -e "\033[0;31m✗\033[0m $*" >&2; exit 1; }

[[ -f $DEB && -f $RPM ]] || fail "Thiếu $DEB hoặc $RPM (chạy scripts/release.sh trước)"
[[ -x $OMO/publish-repo.sh && -x $OMO/sync-r2.sh ]] || fail "Không thấy script kho ở $OMO (đặt OMO_PACKAGING)"

# ── Gói theo từng distro (cùng một binary, chỉ cần glibc ≥ 2.39) ─────
rm -rf "$PKGS"
for d in ubuntu24.04 ubuntu26.04 debian13; do
  mkdir -p "$PKGS/$d" && cp "$DEB" "$PKGS/$d/auto-sync_${NUM}_amd64.deb"
done
mkdir -p "$PKGS/fedora45" && cp "$RPM" "$PKGS/fedora45/auto-sync-$NUM-1.x86_64.rpm"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/autosync-pkg.XXXXXX")
sed "s/^pkgver=.*/pkgver=$NUM/" packaging/arch/PKGBUILD >"$WORK/PKGBUILD"
cp "$DEB" "$WORK/"
(cd "$WORK" && makepkg -f --noconfirm --nodeps >"$WORK/makepkg.log" 2>&1) || fail "makepkg lỗi, xem $WORK/makepkg.log"
mkdir -p "$PKGS/arch" && cp "$WORK"/auto-sync-"$NUM"-1-x86_64.pkg.tar.zst "$PKGS/arch/"
ok "Gói: arch, ubuntu24.04, ubuntu26.04, debian13, fedora45"

# ── Cài thử trong container từng distro: mọi thư viện app cần phải có ──
check='ldd /usr/bin/autosync-app | grep "not found" && exit 1; test -f /usr/share/applications/AutoSync.desktop'
try() { # distro image install-command
  "$CT" run --rm -q -v "$(realpath "$PKGS"):/pkgs:ro" "$2" bash -c "$3 >/tmp/i.log 2>&1 || { tail -20 /tmp/i.log; exit 1; }; $check" ||
    fail "Cài thử $1 lỗi"
  ok "Cài thử $1"
}
for d in ubuntu24.04 ubuntu26.04 debian13; do
  img=$(case $d in ubuntu24.04) echo ubuntu:24.04 ;; ubuntu26.04) echo ubuntu:26.04 ;; debian13) echo debian:13 ;; esac)
  try "$d" "docker.io/library/$img" "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq /pkgs/$d/*.deb"
done
try fedora45 docker.io/library/fedora:45 "dnf -y -q install /pkgs/fedora45/*.rpm"
try arch docker.io/library/archlinux:latest "pacman -Sy --noconfirm >/dev/null && pacman -U --noconfirm /pkgs/arch/*.pkg.tar.zst"

if (( DRY )); then
  "$OMO/publish-repo.sh" "$PKGS" "$WORK/repo-test" >"$WORK/repo.log" 2>&1 || fail "Dựng thử kho lỗi, xem $WORK/repo.log"
  ok "Chạy thử xong (kho thử ở $WORK/repo-test), không đẩy gì"
  exit 0
fi

# ── Kho chung: tải về, thêm gói, ký, đẩy lên R2 ──────────────────────
MIRROR=${XDG_CACHE_HOME:-$HOME/.cache}/oh-my-oops-pkg
"$OMO/sync-r2.sh" pull "$MIRROR" >"$WORK/repo.log" 2>&1 || fail "Tải kho từ R2 lỗi, xem $WORK/repo.log"
"$OMO/publish-repo.sh" "$PKGS" "$MIRROR" >>"$WORK/repo.log" 2>&1 || fail "Cập nhật kho lỗi, xem $WORK/repo.log"
"$OMO/sync-r2.sh" push "$MIRROR" >>"$WORK/repo.log" 2>&1 || fail "Đẩy kho lên R2 lỗi, xem $WORK/repo.log"
got=$(curl -fsS "https://pkg.ohmyoops.org/apt/dists/noble/main/binary-amd64/Packages" |
  awk -v v="$NUM" '/^Package: /{p=$2} /^Version: /{if (p=="auto-sync" && $2==v) n++} END{print n+0}')
(( got > 0 )) || fail "pkg.ohmyoops.org chưa có auto-sync $NUM sau khi đẩy"
ok "Kho https://pkg.ohmyoops.org đã có auto-sync $NUM (pacman, apt, dnf)"
rm -rf "$WORK"
