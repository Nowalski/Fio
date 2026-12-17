#!/usr/bin/env bash
# Fio Win64 runtime, cross-compiled only from reviewed source archives.
# Build in an isolated Linux container with no network and no host PATH.
set -euo pipefail
umask 022
export LC_ALL=C.UTF-8 TZ=UTC SOURCE_DATE_EPOCH=1796083200
readonly INPUT=/delivery/.downloads RECIPE=/recipe BUILD=/work/build SRC=/work/src
readonly PREFIX=/work/prefix META=/delivery/config JOBS="${FIO_BUILD_JOBS:-5}"
[[ "$JOBS" =~ ^[1-9][0-9]?$ ]]
mkdir -p "$BUILD" "$SRC" "$PREFIX" "$META" /delivery/runtime
readonly TARGET=x86_64-w64-mingw32
export CC="$TARGET-gcc-posix" CXX="$TARGET-g++-posix"
export PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig:$PREFIX/share/pkgconfig"
export PKG_CONFIG_PATH=
export CFLAGS="-O2 -pipe -fstack-protector-strong"
export CXXFLAGS="$CFLAGS"
export CPPFLAGS="-I$PREFIX/include"
export LDFLAGS="-L$PREFIX/lib -static-libgcc -static-libstdc++"
cat >"$BUILD/cross.ini" <<CROSS
[binaries]
c = '$CC'
cpp = '$CXX'
ar = '$TARGET-ar'
strip = '$TARGET-strip'
windres = '$TARGET-windres'
nm = '$TARGET-nm'
dlltool = '$TARGET-dlltool'
nasm = 'nasm'
pkg-config = 'pkgconf'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
[built-in options]
buildtype = 'release'
default_library = 'shared'
c_args = ['-O2', '-fstack-protector-strong', '-I$PREFIX/include']
cpp_args = ['-O2', '-fstack-protector-strong', '-I$PREFIX/include']
c_link_args = ['-static-libgcc', '-L$PREFIX/lib']
cpp_link_args = ['-static-libgcc', '-static-libstdc++', '-L$PREFIX/lib']
[properties]
needs_exe_wrapper = true
CROSS

python3 - "$RECIPE/sources.json" "$INPUT" "$SRC" <<'PY'
import hashlib, json, pathlib, subprocess, sys
lock, cache, out = map(pathlib.Path, sys.argv[1:])
wanted = json.loads(lock.read_text())
for unit in wanted:
    filename = unit["file"]
    assert pathlib.Path(filename).name == filename
    archive = cache / filename
    with archive.open("rb") as f:
        assert hashlib.file_digest(f, "sha256").hexdigest() == unit["sha256"], filename
    if filename.endswith(".asc"):
        continue
    name = unit["name"]
    assert "/" not in name and not name.startswith(".")
    root = out / name
    stamp = root / ".fio-source-sha256"
    if root.is_dir() and stamp.is_file():
        if stamp.read_text().strip() != unit["sha256"]:
            raise SystemExit(f"{name} changed; choose a new build volume")
    if not root.is_dir():
        root.mkdir()
        subprocess.run(["tar", "-xf", str(archive), "-C", str(root),
                        "--strip-components=1", "--no-same-owner"], check=True)
    stamp.write_text(unit["sha256"] + "\n")
PY
if [[ ! -f "$META/ffmpeg-pgp.txt" ]]; then
    gpghome="$(mktemp -d /work/ffmpeg-gpg.XXXXXX)"
    chmod 700 "$gpghome"
    gpg --homedir "$gpghome" --batch --quiet --import "$INPUT/ffmpeg-devel.asc"
    signer="$(gpg --homedir "$gpghome" --batch --with-colons --list-keys | awk -F: '$1=="fpr" {print $10; exit}')"
    [[ "$signer" == FCF986EA15E6E293A5644F10B4322F04D67658D8 ]]
    gpg --homedir "$gpghome" --batch --status-fd 1 --verify "$INPUT/ffmpeg-9.1.tar.xz.asc" "$INPUT/ffmpeg-9.1.tar.xz" > "$META/ffmpeg-pgp.txt"
    grep -q "VALIDSIG $signer" "$META/ffmpeg-pgp.txt"
fi
dpkg-query -W > "$META/container-packages.txt"
"$CC" --version > "$META/windows-compiler.txt"
cp "$BUILD/cross.ini" "$META/cross.ini"
meson_run() {
    local key="$1"; shift
    meson setup "$BUILD/$key" "$SRC/$key" --cross-file "$BUILD/cross.ini" \
        --prefix="$PREFIX" --libdir=lib --wrap-mode=nodownload "$@"
    meson compile -C "$BUILD/$key" -j "$JOBS"
    meson install -C "$BUILD/$key" --no-rebuild
    cp "$BUILD/$key/meson-info/intro-buildoptions.json" "$META/$key-options.json"
    cp "$BUILD/$key/meson-logs/meson-log.txt" "$META/$key-config.txt"
}
cmake_run() {
    local key="$1"; shift
    cmake -S "$SRC/$key" -B "$BUILD/$key" -G Ninja \
      -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64 \
      -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX" \
      -DCMAKE_RC_COMPILER="$TARGET-windres" -DCMAKE_C_COMPILER_AR="$TARGET-ar" \
      -DCMAKE_CXX_COMPILER_AR="$TARGET-ar" -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_INSTALL_PREFIX="$PREFIX" -DCMAKE_INSTALL_LIBDIR=lib "$@"
    cmake --build "$BUILD/$key" --parallel "$JOBS"
    cmake --install "$BUILD/$key"
    # JPEG XL provenance is produced from the same offline build by collect.py.
    # Leave the path-bearing raw cache in the disposable work volume.
    if [[ "$key" != jpegxl ]]; then
        cp "$BUILD/$key/CMakeCache.txt" "$META/$key-config.txt"
    fi
}
cached() {
    local key="$1"; shift
    if [[ ! -e "$BUILD/$key.done" ]]; then
        printf '\n=== Build %s from locked sources ===\n' "$key"
        "$@"
        touch "$BUILD/$key.done"
    fi
}
build_shaderc() {
    for dep in glslang spirv-tools spirv-headers; do
        [[ -L "$SRC/shaderc/third_party/$dep" ]] ||
            ln -sT "$SRC/$dep" "$SRC/shaderc/third_party/$dep"
    done
    cmake_run shaderc -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON \
      -DSHADERC_SKIP_COPYRIGHT_CHECK=ON -DBUILD_SHARED_LIBS=OFF
}
build_zlib() {
    cmake_run zlib -DZLIB_COMPAT=ON -DZLIB_ENABLE_TESTS=OFF -DBUILD_TESTING=OFF -DBUILD_SHARED_LIBS=ON
    [[ -e "$PREFIX/lib/libz.dll.a" ]] ||
      ln -s libzlib.dll.a "$PREFIX/lib/libz.dll.a"
}
build_jpegxl() {
    # Submodule commits are the ones recorded by libjxl 0.13.0; no source
    # provisioning and no host libraries even if the toolchain changes.
    for dep in brotli highway skcms; do
        local dest="$SRC/jpegxl/third_party/$dep"
        if [[ -L "$dest" ]]; then
            [[ "$(readlink "$dest")" == "$SRC/$dep" ]]
        else
            # Archive exports include empty gitlink placeholders. Refuse
            # to change anything except the known empty directory.
            if [[ -d "$dest" ]]; then rmdir "$dest"; fi
            ln -sT "$SRC/$dep" "$dest"
        fi
    done
    cmake_run jpegxl -DBUILD_SHARED_LIBS=ON -DBUILD_TESTING=OFF -DPROVISION_DEPENDENCIES=OFF \
      -DJPEGXL_ENABLE_TOOLS=OFF -DJPEGXL_ENABLE_DEVTOOLS=OFF -DJPEGXL_ENABLE_FUZZERS=OFF \
      -DJPEGXL_ENABLE_DOXYGEN=OFF -DJPEGXL_ENABLE_MANPAGES=OFF -DJPEGXL_ENABLE_BENCHMARK=OFF \
      -DJPEGXL_ENABLE_EXAMPLES=OFF -DJPEGXL_ENABLE_JNI=OFF -DJPEGXL_ENABLE_SJPEG=OFF \
      -DJPEGXL_ENABLE_OPENEXR=OFF -DJPEGXL_ENABLE_VIEWERS=OFF -DJPEGXL_ENABLE_PLUGINS=OFF \
      -DJPEGXL_ENABLE_TCMALLOC=OFF -DJPEGXL_ENABLE_SKCMS=ON -DJPEGXL_ENABLE_TRANSCODE_JPEG=OFF
    pkgconf --exists 'libjxl = 0.13.0' 'libjxl_threads = 0.13.0'
}
build_ffmpeg() {
    mkdir -p "$BUILD/ffmpeg"
    pushd "$BUILD/ffmpeg"
    "$SRC/ffmpeg/configure" --prefix="$PREFIX" --arch=x86_64 --target-os=mingw32 \
      --cross-prefix="$TARGET-" --cc="$CC" --cxx="$CXX" --enable-cross-compile \
      --pkg-config=pkgconf --extra-cflags="$CFLAGS $CPPFLAGS" --extra-ldflags="$LDFLAGS" \
      --disable-autodetect --disable-nonfree --disable-libzvbi --enable-gpl --enable-version3 \
      --disable-static --enable-shared --disable-doc --disable-programs --disable-debug \
      --enable-d3d11va --enable-dxva2 --enable-schannel --enable-libdav1d --enable-zlib \
      --enable-libjxl --disable-encoder=libjxl,libjxl_anim \
      --disable-decoder=libjxl_anim --disable-demuxer=jpegxl_anim
    grep -E '^#define CONFIG_(LIBZVBI|LIBZVBI_TELETEXT_DECODER|NONFREE) 1$' config.h config_components.h &&
        { echo 'Unapproved component enabled' >&2; exit 1; }
    grep -q '^#define CONFIG_SCHANNEL 1$' config.h
    grep -q '^#define CONFIG_D3D11VA 1$' config.h
    grep -q '^#define CONFIG_LIBJXL 1$' config.h
    grep -q '^#define CONFIG_LIBJXL_DECODER 1$' config_components.h
    if grep -Eq '^#define CONFIG_(LIBJXL(_ANIM)?_ENCODER|LIBJXL_ANIM_DECODER|JPEGXL_ANIM_DEMUXER) 1$' config_components.h; then
        echo 'Only the reviewed still-image JPEG XL decode path may be enabled.' >&2
        return 1
    fi
    make -j "$JOBS"
    make install
    cp config.h config_components.h ffbuild/config.log ffbuild/config.mak "$META/"
    popd
}
case "${1:-all}" in
  deps|all)
    cached zlib build_zlib
    cached dav1d meson_run dav1d -Denable_tools=false -Denable_tests=false
    cached jpegxl build_jpegxl
    cached ffmpeg build_ffmpeg
    ;;
  shader) ;;
  *) echo "usage: build.sh [all|deps|shader]" >&2; exit 2 ;;
esac
if [[ "${1:-all}" == deps ]]; then exit 0; fi
cached shaderc build_shaderc
cached spirv-cross cmake_run spirv-cross -DSPIRV_CROSS_SHARED=ON -DSPIRV_CROSS_CLI=OFF -DSPIRV_CROSS_STATIC=OFF -DSPIRV_CROSS_ENABLE_TESTS=OFF
if [[ "${1:-all}" == shader ]]; then exit 0; fi
cached lcms meson_run lcms -Dtests=disabled -Dutils=false -Dversionedlibs=false
cached vulkan-headers cmake_run vulkan-headers -DVULKAN_HEADERS_ENABLE_TESTS=OFF
cached placebo meson_run placebo -Dd3d11=enabled -Dshaderc=enabled -Dglslang=disabled \
    -Dopengl=disabled -Dvulkan=disabled -Dlcms=enabled -Ddemos=false -Dlibdovi=disabled -Dxxhash=disabled
cached freetype meson_run freetype -Dharfbuzz=disabled -Dzlib=enabled -Dpng=disabled -Dbrotli=disabled -Dbzip2=disabled
cached fribidi meson_run fribidi -Dtests=false -Ddocs=false
cached harfbuzz meson_run harfbuzz --auto-features=disabled -Dfreetype=enabled
cached ass meson_run ass -Ddirectwrite=enabled -Dfontconfig=disabled -Dlibunibreak=disabled
printf '%s\n' '0.42.0' > "$SRC/mpv/VERSION"
cached mpv meson_run mpv -Dlibmpv=true -Dcplayer=false -Dgpl=true -Dbuild-date=false \
    -Dd3d11=enabled -Dd3d-hwaccel=enabled -Dwasapi=enabled -Dshaderc=enabled -Dspirv-cross=enabled \
    -Dlcms2=enabled -Dlua=disabled -Djavascript=disabled -Dlibcurl=disabled -Dgl=disabled \
    -Dvulkan=disabled -Dwin32-smtc=disabled -Dmanpage-build=disabled -Dzlib=enabled
echo 'Cross compilation succeeded; distribution still requires PE import/source/Windows gates.'
find "$PREFIX/bin" -maxdepth 1 -type f -iname '*.dll' -print | sort
