#!/usr/bin/env bash
set -euo pipefail
# Only this disposable container gains source repository index entries.
sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/debian.sources
apt-get update
cd /delivery
install -d compiler-sources compiler-notices
gcc_src="$(dpkg-query -W -f='${source:Package}=${source:Version}' gcc-mingw-w64-x86-64-posix-runtime)"
mingw_src="$(dpkg-query -W -f='${source:Package}=${source:Version}' mingw-w64-x86-64-dev)"
printf '%s\n' "$gcc_src" "$mingw_src" > compiler-sources/selection.txt
pushd compiler-sources
# Debian's gcc-mingw-w64 recipes use the exact upstream GCC source package
# identified by the Debian part of the cross compiler's binary version.
apt-get source --download-only "$gcc_src" "$mingw_src" 'gcc-14=14.2.0-19'
sha256sum *.dsc *.tar.* > SHA256SUMS.txt
popd
for package in gcc-mingw-w64-x86-64-posix-runtime gcc-mingw-w64-base mingw-w64-x86-64-dev mingw-w64-common; do
    notice="/usr/share/doc/$package/copyright"
    [[ ! -f "$notice" ]] || cp -L "$notice" "compiler-notices/$package.txt"
done
