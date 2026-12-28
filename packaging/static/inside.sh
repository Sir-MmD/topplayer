#!/bin/bash
# Runs in the container. Builds the libraries once per processor type, then the player.
set -euo pipefail
arch=$1
case $arch in
    x86_64) deb=amd64 ;;
    aarch64) deb=arm64 ;;
    *) echo "Unknown processor type: $arch" >&2; exit 1 ;;
esac
triple=$arch-linux-gnu
root=/work/$arch/root build=/work/$arch/build stamps=/work/$arch/done
libs=$root/usr/lib/$triple
mkdir -p "$build" "$stamps"

# A copy of the system folder where only the C library can be linked as a shared one.
if [ ! -d "$root" ]; then
    new=$root.$(date +%s)
    cp -a /sysroot/$deb "$new"
    mkdir -p "$new/shared"
    find "$new/usr/lib" -name 'lib*.so' ! -name libc.so ! -name libm.so ! -name libmvec.so -exec mv -t "$new/shared" {} +
    # A linker script, which Rust takes for an archive.
    mv "$new/usr/lib/$triple/libm.a" "$new/shared/"
    # Rust asks for the shared unwinder by name.
    cp "$($triple-gcc -print-file-name=libgcc_eh.a)" "$new/usr/lib/$triple/libgcc_s.a"
    mv "$new" "$root"
fi

export PATH=/work/$arch/bin:$PATH
mkdir -p /work/$arch/bin
cat > /work/$arch/bin/$triple-pkg-config <<SH
#!/bin/sh
export PKG_CONFIG_SYSROOT_DIR=$root
export PKG_CONFIG_LIBDIR=$root/usr/local/lib/pkgconfig:$libs/pkgconfig:$root/usr/share/pkgconfig
exec pkg-config "\$@"
SH
chmod +x /work/$arch/bin/$triple-pkg-config
pc=$triple-pkg-config
flags="-O2 -fPIC -ffunction-sections -fdata-sections -ffile-prefix-map=/work=."
list="'$(echo $flags | sed "s/ /','/g")'"
cat > /work/$arch/meson.ini <<INI
[binaries]
c = ['$triple-gcc', '--sysroot=$root']
cpp = ['$triple-g++', '--sysroot=$root']
ar = '$triple-ar'
nm = '$triple-nm'
strip = '$triple-strip'
objcopy = '$triple-objcopy'
pkg-config = '$pc'
[built-in options]
c_args = [$list]
cpp_args = [$list]
[properties]
needs_exe_wrapper = true
[host_machine]
system = 'linux'
cpu_family = '$arch'
cpu = '$arch'
endian = 'little'
INI

once() { # NAME COMMAND...: do it unless it was done before
    local name=$1; shift
    [ -e "$stamps/$name" ] && return
    echo ">> $name"
    # In the background, because bash forgets "stop at errors" inside an if.
    (set -e; "$@") > "$build/$name.log" 2>&1 &
    if ! wait $!; then
        tail -40 "$build/$name.log" >&2
        exit 1
    fi
    touch "$stamps/$name"
}
fresh() { rm -rf "${build:?}/${1:?}"; }
unpack() { fresh "$1"; mkdir -p "$build/$1"; tar xf /work/src/$2 -C "$build/$1" --strip-components=1; cd "$build/$1"; }
with_meson() { # NAME ARCHIVE OPTIONS...
    local name=$1 file=$2; shift 2
    if [ -d "/work/src/$file" ]; then fresh "$name"; cp -a "/work/src/$file" "$build/$name"; cd "$build/$name"; else unpack "$name" "$file"; fi
    if [ "$(type -t "patch_$name")" = function ]; then "patch_$name"; fi
    meson setup out --cross-file /work/$arch/meson.ini --prefix=/usr/local --libdir=lib --buildtype=release --default-library=static --prefer-static -Dwrap_mode=nodownload "$@"
    ninja -C out
    DESTDIR=$root meson install -C out --no-rebuild
}
here_cmake() { # OPTIONS...: build the current folder
    cmake -S . -B out -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=$arch \
        -DCMAKE_C_COMPILER=$triple-gcc -DCMAKE_CXX_COMPILER=$triple-g++ -DCMAKE_SYSROOT="$root" -DCMAKE_C_FLAGS="$flags" -DCMAKE_CXX_FLAGS="$flags" -DPKG_CONFIG_EXECUTABLE="$(which $pc)" \
        -DCMAKE_FIND_ROOT_PATH="$root" -DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DBUILD_SHARED_LIBS=OFF "$@"
    ninja -C out
    DESTDIR=$root cmake --install out
}
with_cmake() { local name=$1 file=$2; shift 2; unpack "$name" "$file"; here_cmake "$@"; } # NAME ARCHIVE OPTIONS...
here_configure() { # OPTIONS...: build the current folder
    ./configure --host=$triple --prefix=/usr/local --disable-shared --enable-static CC="$triple-gcc --sysroot=$root" CXX="$triple-g++ --sysroot=$root" PKG_CONFIG=$pc CFLAGS="$flags" CXXFLAGS="$flags" "$@"
    make -j"${jobs:-$(nproc)}"
    make install DESTDIR="$root"
}
with_configure() { local name=$1 file=$2; shift 2; unpack "$name" "$file"; here_configure "$@"; } # NAME ARCHIVE OPTIONS...

lazy() { # NAME SONAME
    local real p; real=$(ls "$libs/$2"* | head -1)
    python3 /repo/packaging/static/lazy.py $arch $triple-nm "$real" "$2" "$build/lazy-$1.c"
    $triple-gcc --sysroot="$root" -O2 -fPIC -c "$build/lazy-$1.c" -o "$build/lazy-$1.o"
    $triple-ar rcs "$libs/lib$1.a" "$build/lazy-$1.o"
    for p in "$libs"/pkgconfig/{lib$1,$1}.pc; do if [ -e "$p" ]; then sed -i '/^Libs.private/d; /^Requires.private/d' "$p"; fi; done
}
all_lazy() { lazy va libva.so.2; lazy va-drm libva-drm.so.2; lazy asound libasound.so.2; lazy pulse libpulse.so.0; lazy udev libudev.so.1; lazy EGL libEGL.so.1; }
once lazy all_lazy

codec_headers() { unpack nv-codec-headers nv-codec-headers.tar.gz; make install PREFIX=/usr/local DESTDIR="$root"; }
once nv-codec-headers codec_headers
# Without ICU, whose tables alone take 28 MB.
xml() {
    unpack libxml2 libxml2.tar.xz
    ./configure --host=$triple --prefix=/usr/local --disable-shared --enable-static --without-python --without-icu --without-lzma --without-zlib --without-iconv --without-http --without-ftp \
        CC="$triple-gcc --sysroot=$root" CFLAGS="$flags"
    make -j"$(nproc)" libxml2.la
    make install-libLTLIBRARIES install-data DESTDIR="$root"
    mv "$libs/libxml2.a" "$libs/pkgconfig/libxml-2.0.pc" "$root/shared/"
}
once libxml2 xml
once udfread with_meson udfread udfread.tar.bz2
once libdrm with_meson libdrm libdrm.tar.xz -Dintel=disabled -Dradeon=disabled -Damdgpu=disabled -Dnouveau=disabled -Dvmwgfx=disabled -Dtests=false -Dman-pages=disabled -Dvalgrind=disabled -Dcairo-tests=disabled
tar xf /work/src/hwdata.tar.gz -C "$build"; mkdir -p /usr/share/hwdata; cp "$build"/hwdata-*/pnp.ids /usr/share/hwdata/
once libdisplay-info with_meson libdisplay-info libdisplay-info.tar.xz
once dav1d with_meson dav1d dav1d.tar.xz -Denable_tools=false -Denable_tests=false
once harfbuzz with_meson harfbuzz harfbuzz.tar.xz -Dfreetype=enabled -Dglib=disabled -Dgobject=disabled -Dicu=disabled -Dcairo=disabled -Dtests=disabled -Ddocs=disabled -Dutilities=disabled
# New enough to read the font settings of current systems.
fonts() {
    with_meson fontconfig fontconfig.tar.xz --sysconfdir=/etc --localstatedir=/var --datadir=/usr/share -Dxml-backend=expat -Dtests=disabled -Dtools=disabled -Ddoc=disabled -Dnls=disabled -Dcache-build=disabled
    mv "$libs/libfontconfig.a" "$libs/pkgconfig/fontconfig.pc" "$root/shared/"
}
once fontconfig fonts
once libass with_meson libass libass.tar.xz -Dfontconfig=enabled -Dasm=enabled -Dlibunibreak=disabled -Dtest=disabled
once lcms2 with_meson lcms2 lcms2.tar.gz -Dtests=disabled -Dutils=false
once rubberband with_meson rubberband rubberband.tar.bz2 -Dfft=builtin -Dresampler=builtin -Dcmdline=disabled -Djni=disabled -Dladspa=disabled -Dlv2=disabled -Dvamp=disabled -Dtests=disabled
once libarchive with_cmake libarchive libarchive.tar.xz -DBUILD_TESTING=OFF -DENABLE_TEST=OFF -DENABLE_TAR=OFF -DENABLE_CPIO=OFF -DENABLE_CAT=OFF -DENABLE_UNZIP=OFF -DENABLE_OPENSSL=OFF -DENABLE_LIBXML2=OFF \
    -DENABLE_EXPAT=OFF -DENABLE_ACL=OFF -DENABLE_XATTR=OFF -DENABLE_ZSTD=OFF -DENABLE_LZ4=OFF -DENABLE_LIBB2=OFF -DENABLE_NETTLE=OFF -DENABLE_ICONV=OFF
once libplacebo with_meson libplacebo libplacebo -Dvulkan=disabled -Dopengl=enabled -Dglslang=disabled -Dshaderc=disabled -Dd3d11=disabled -Dlcms=enabled -Dlibdovi=disabled -Dunwind=disabled -Dxxhash=disabled -Ddemos=false -Dtests=false

prefix=$root/usr/local pc_prefix=/usr/local
. /repo/packaging/decoders.sh

codecs() {
    unpack ffmpeg ffmpeg.tar.xz
    # libbluray has a function of the same name.
    sed -i 's/\bdec_init\b/tool_dec_init/g' fftools/*.c fftools/*.h
    ./configure --prefix=/usr/local --enable-cross-compile --target-os=linux --arch=$arch --cross-prefix=$triple- --sysroot="$root" --pkg-config=$pc --pkg-config-flags=--static \
        --extra-cflags="$flags -I$root/usr/local/include" --extra-ldflags="-L$root/usr/local/lib" --extra-libs="-lstdc++ -lm -lpthread" \
        --enable-static --disable-shared --enable-pic --disable-debug --disable-doc --disable-ffplay --enable-gpl --enable-version3 --disable-autodetect \
        --enable-iconv --enable-zlib --enable-bzlib --enable-lzma --enable-openssl --enable-libxml2 --enable-libdav1d --enable-libaom --enable-libx264 --enable-libmp3lame --enable-libwebp --enable-libzimg \
        --enable-libass --enable-libfreetype --enable-libfontconfig --enable-libharfbuzz --enable-libfribidi --enable-libbluray --enable-libdrm --enable-vaapi --enable-ffnvcodec --enable-nvdec --enable-cuvid --enable-nvenc --enable-v4l2-m2m $more_decoders \
        || { tail -30 ffbuild/config.log; exit 1; }
    make -j"$(nproc)"
    make install DESTDIR="$root"
    # Both programs as one object each, so that the player can run them itself.
    local t objects; for t in ffmpeg ffprobe; do
        mv ${t}_g ${t}_before
        objects=$(make V=1 ${t}_g | tr ' ' '\n' | grep '^fftools/.*\.o$' | sort -u)
        $triple-ld -r $objects -o $t-all.o
        $triple-objcopy --redefine-sym main=${t}_main --keep-global-symbol=${t}_main $t-all.o
    done
    $triple-ar rcs "$root/usr/local/lib/libfftools.a" ffmpeg-all.o ffprobe-all.o
}
once ffmpeg codecs
patch_mpv() { patch -p1 < /repo/packaging/mpv-dolby-vision.patch; }
once mpv with_meson mpv mpv.tar.gz -Dauto_features=disabled -Dcplayer=false -Dlibmpv=true -Dbuild-date=false -Dlua=luajit -Dgl=enabled -Dplain-gl=enabled -Degl=enabled -Ddrm=enabled -Dvaapi=enabled -Dvaapi-drm=enabled \
    -Dcuda-hwaccel=enabled -Dcuda-interop=enabled -Dalsa=enabled -Dpulse=enabled -Dcdda=enabled -Ddvdnav=enabled -Dlibbluray=enabled -Ddvbin=enabled -Dlcms2=enabled -Dlibarchive=enabled -Dlibavdevice=enabled \
    -Drubberband=enabled -Duchardet=enabled -Dzimg=enabled -Dzlib=enabled -Diconv=enabled -Dvector=enabled

# The player.
target=$arch-unknown-linux-gnu
up=$(echo $target | tr 'a-z-' 'A-Z_')
export CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/$arch/cargo TOPPLAYER_STATIC=1
export CARGO_TARGET_${up}_LINKER=$triple-gcc CC_${target//-/_}=$triple-gcc CFLAGS_${target//-/_}="--sysroot=$root" PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG=$pc PKG_CONFIG_ALL_STATIC=1
export RUSTFLAGS="-L native=$root/usr/local/lib -L native=$libs -C link-arg=--sysroot=$root -C link-arg=-static-libgcc --remap-path-prefix=/repo=. --remap-path-prefix=/work=."
every="-Wl,--start-group -lmpv -lfftools $($pc --static --libs mpv libavformat libavcodec libavfilter libavdevice libavutil fontconfig) -Wl,--end-group"
every="${every//-lstdc++/} $($triple-g++ -print-file-name=libstdc++.a) -lm -lgcc -lgcc_eh -lc"
export TOPPLAYER_LINK=$every
cd /repo
cargo build --locked --release --target $target -p topplayer
# The player's own tests, on the libraries that are really inside. qemu stands in for the other processor.
[ $arch = "$(uname -m)" ] || export CARGO_TARGET_${up}_RUNNER="qemu-$arch-static -L $root"
cargo test --locked --release --target $target -p topplayer 2>&1 | grep -E "^test |^error|panicked|result:" | grep -v "\.\.\. ok$" || true
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p /work/out
$triple-strip -o /work/out/topplayer-$version-linux-$arch $CARGO_TARGET_DIR/$target/release/topplayer
# The license texts of everything inside, to hand out together with the file.
{
    echo "TopPlayer $version holds the software below. TopPlayer itself: GPL-3.0-only."
    echo "Sources: packaging/static/sources.txt, and Ubuntu 22.04 for the packages named by /usr/share/doc."
    for f in LICENSE crates/app/fonts/OFL.txt crates/mvc/vendor/edge264/LICENSE_BSD.txt; do printf '\n\n==== %s ====\n\n' "$f"; cat "/repo/$f"; done
    find "$build" -maxdepth 2 -type f \( -iname 'COPYING*' -o -iname 'LICENSE*' \) | sort | while read -r f; do printf '\n\n==== %s ====\n\n' "${f#"$build"/}"; cat "$f"; done
    for p in libfreetype-dev libfribidi-dev libexpat1-dev libpng-dev zlib1g-dev libbz2-dev liblzma-dev libbrotli-dev libssl-dev libx264-dev libmp3lame-dev libwebp-dev libaom-dev libzimg-dev \
        libdvdread-dev libdvdnav-dev libbluray-dev libcdio-paranoia-dev libcdio-dev libuchardet-dev libluajit-5.1-dev uuid-dev libstdc++-11-dev; do
        f=$(readlink -f "$root/usr/share/doc/$p" 2>/dev/null)/copyright
        if [ -f "$f" ]; then printf '\n\n==== %s ====\n\n' "$p"; cat "$f"; else echo "no license text for $p" >&2; fi
    done
} > /work/out/topplayer-$version-licenses.txt
# Only the C library may be left outside.
if $triple-readelf -d /work/out/topplayer-$version-linux-$arch | grep NEEDED | grep -vE '\[(libc|libm|ld-linux[-a-z0-9_]*)\.so'; then
    echo "The file above needs a library that should be inside." >&2
    exit 1
fi
