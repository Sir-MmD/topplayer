#!/bin/bash
# Runs in the container. Builds the libraries once per system and processor type, then the player.
set -euo pipefail
system=$1 arch=$2
id=$system-$arch
root=/work/$id/root build=/work/$id/build stamps=/work/$id/done bin=/work/$id/bin
mkdir -p "$root/lib/pkgconfig" "$root/include" "$build" "$stamps" "$bin"
export PATH=$bin:$PATH

tool() { printf '#!/bin/sh\nexec %s "$@"\n' "$2" > "$bin/$1"; chmod +x "$bin/$1"; }
flags="-O2 -ffunction-sections -fdata-sections -ffile-prefix-map=/work=."
if [ "$system" = windows ]; then
    host=$arch-w64-mingw32 target=$arch-pc-windows-gnullvm cpu=$arch
    CC=$host-clang CXX=$host-clang++
    for t in ar ranlib nm; do tool $host-tool-$t llvm-$t; done
    # The second one is for mpv, which only checks for it when it builds its own Direct3D output.
    flags="$flags -D_WIN32_WINNT=0x0A00 -DHAVE_DXGI_DEBUG_D3D11=1"
    cmake_system=Windows meson_system=windows
else
    cpu=$arch; [ $arch = aarch64 ] && cpu=arm64
    host=$arch-apple-darwin target=$arch-apple-darwin
    sdk=$(ls -d /xcode/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX*.sdk | head -1)
    runtime=$(ls /xcode/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/lib/clang/*/lib/darwin/libclang_rt.osx.a | head -1)
    export MACOSX_DEPLOYMENT_TARGET=11.0 SDKROOT=$sdk
    ln -sf /opt/llvm/bin/lld "$bin/ld64.lld"
    # cmake insists on this one, even though nothing here needs it.
    ln -sf "$(which llvm-objcopy)" "$bin/install_name_tool"
    # The linker words are unused when it only compiles, and some builds take that for an error.
    basic="--target=$cpu-apple-macos$MACOSX_DEPLOYMENT_TARGET -isysroot $sdk --start-no-unused-arguments -fuse-ld=lld --ld-path=$bin/ld64.lld --end-no-unused-arguments"
    tool $host-clang "clang $basic"
    printf '#!/bin/sh\nexec clang++ %s -nostdinc++ -isystem %s/usr/include/c++/v1 "$@"\n' "$basic" "$sdk" > "$bin/$host-clang++"; chmod +x "$bin/$host-clang++"
    CC=$host-clang CXX=$host-clang++
    cmake_system=Darwin meson_system=darwin
fi
AR=llvm-ar RANLIB=llvm-ranlib NM=llvm-nm STRIP=llvm-strip
pc=$bin/$host-pkg-config
printf '#!/bin/sh\nexport PKG_CONFIG_LIBDIR=%s/lib/pkgconfig PKG_CONFIG_PATH=\nexec pkg-config --static "$@"\n' "$root" > "$pc"; chmod +x "$pc"

list="'$(echo $flags -I$root/include | sed "s/ /','/g")'"
cat > /work/$id/meson.ini <<INI
[binaries]
c = '$CC'
cpp = '$CXX'
objc = '$CC'
ar = '$AR'
nm = '$NM'
strip = '$STRIP'
windres = '$arch-w64-mingw32-windres'
pkg-config = '$pc'
[built-in options]
c_args = [$list]
cpp_args = [$list]
objc_args = [$list]
c_link_args = ['-L$root/lib']
cpp_link_args = ['-L$root/lib']
objc_link_args = ['-L$root/lib']
[properties]
needs_exe_wrapper = true
[host_machine]
system = '$meson_system'
cpu_family = '$arch'
cpu = '$arch'
endian = 'little'
INI
[ $meson_system = darwin ] && printf "subsystem = 'macos'\nkernel = 'xnu'\n" >> /work/$id/meson.ini

once() { # NAME COMMAND...: do it unless it was done before
    local name=$1; shift
    [ -e "$stamps/$name" ] && return
    echo ">> $name"
    # In the background, because bash forgets "stop at errors" inside an if.
    (set -e; "$@") > "$build/$name.log" 2>&1 &
    if ! wait $!; then
        (grep -E 'error|Error|ERROR|undefined' "$build/$name.log" | tail -15; echo ...; tail -20 "$build/$name.log") >&2
        exit 1
    fi
    touch "$stamps/$name"
}
fresh() { rm -rf "${build:?}/${1:?}"; }
unpack() { # NAME FILE: into its own folder, which becomes the current one
    fresh "$1"
    if [ -d "/work/src/$2" ]; then cp -a "/work/src/$2" "$build/$1"; else mkdir -p "$build/$1"; tar xf "/work/src/$2" -C "$build/$1" --strip-components=1; fi
    cd "$build/$1"
}
with_meson() { # NAME FILE OPTIONS...
    local name=$1 file=$2; shift 2
    unpack "$name" "$file"
    if [ "$(type -t "patch_$name")" = function ]; then "patch_$name"; fi
    meson setup out --cross-file /work/$id/meson.ini --prefix="$root" --libdir=lib --buildtype=release --default-library=static --prefer-static -Dwrap_mode=nodownload "$@"
    ninja -C out
    meson install -C out --no-rebuild
}
here_cmake() { # OPTIONS...: build the current folder
    cmake -S . -B out -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$root" -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_SYSTEM_NAME=$cmake_system -DCMAKE_SYSTEM_PROCESSOR=$cpu \
        -DCMAKE_C_COMPILER=$CC -DCMAKE_CXX_COMPILER=$CXX -DCMAKE_RC_COMPILER=$arch-w64-mingw32-windres -DCMAKE_AR=$(which $AR) -DCMAKE_RANLIB=$(which $RANLIB) -DPKG_CONFIG_EXECUTABLE="$(which $pc)" \
        -DCMAKE_C_FLAGS="$flags" -DCMAKE_CXX_FLAGS="$flags" ${sdk:+-DCMAKE_OSX_SYSROOT=$sdk -DCMAKE_OSX_ARCHITECTURES=$cpu} \
        -DCMAKE_FIND_ROOT_PATH="$root" -DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DBUILD_SHARED_LIBS=OFF "$@"
    ninja -C out
    cmake --install out
}
with_cmake() { local name=$1 file=$2; shift 2; unpack "$name" "$file"; here_cmake "$@"; } # NAME FILE OPTIONS...
here_configure() { # OPTIONS...: build the current folder
    # Old packages have not heard of these processors yet.
    find . -name config.sub -exec cp /usr/share/misc/config.sub {} \; -o -name config.guess -exec cp /usr/share/misc/config.guess {} \;
    ./configure --host=$host --prefix="$root" --disable-shared --enable-static CC=$CC CXX=$CXX AR=$AR RANLIB=$RANLIB NM=$NM STRIP=$STRIP PKG_CONFIG="$pc" \
        CFLAGS="$flags -std=gnu17 -Wno-error=implicit-function-declaration -Wno-error=int-conversion -Wno-error=incompatible-function-pointer-types" CPPFLAGS="-I$root/include" LDFLAGS="-L$root/lib" "$@"
    make -j"${jobs:-$(nproc)}"
    make install
}
with_configure() { local name=$1 file=$2; shift 2; unpack "$name" "$file"; here_configure "$@"; } # NAME FILE OPTIONS...
describe() { # NAME VERSION LIBS: for packages that come without this file
    printf 'Name: %s\nDescription: %s\nVersion: %s\nLibs: -L%s/lib %s\nCflags: -I%s/include\n' "$1" "$1" "$2" "$root" "$3" "$root" > "$root/lib/pkgconfig/$1.pc"
}

compile() { # LIBRARY FILES...
    local lib=$1; shift; local f
    for f in "$@"; do $CC $flags -I. $own -c "$f" -o "$(basename "$f" .c).o" & done; wait
    $AR rcs "$root/lib/lib$lib.a" $(for f in "$@"; do echo "$(basename "$f" .c).o"; done)
}
zlib() { unpack zlib zlib.tar.gz; own="-DHAVE_UNISTD_H -DHAVE_STDARG_H" compile z adler32.c compress.c crc32.c deflate.c gzclose.c gzlib.c gzread.c gzwrite.c infback.c inffast.c inflate.c inftrees.c trees.c uncompr.c zutil.c; cp zlib.h zconf.h "$root/include/"; describe zlib 1.3.1 -lz; }
bzip2() { unpack bzip2 bzip2.tar.gz; own="-D_FILE_OFFSET_BITS=64" compile bz2 blocksort.c huffman.c crctable.c randtable.c compress.c decompress.c bzlib.c; cp bzlib.h "$root/include/"; describe bzip2 1.0.8 -lbz2; }
once zlib zlib
once bzip2 bzip2
once xz with_configure xz xz.tar.xz --disable-xz --disable-xzdec --disable-lzmadec --disable-lzmainfo --disable-scripts --disable-doc --disable-nls
if [ $system = windows ]; then
    sed -i 's/^Cflags:.*/& -DLZMA_API_STATIC/' "$root/lib/pkgconfig/liblzma.pc"
    iconv() { unpack win-iconv win-iconv.tar.gz; own="-DUSE_LIBICONV_DLL=0" compile iconv win_iconv.c; cp iconv.h "$root/include/"; describe iconv 0.0.8 -liconv; }
    once iconv iconv
    # mpv's build looks for this one in the compiler's folder only.
    cp "$root/lib/libiconv.a" /opt/llvm/$host/lib/
fi
once freetype with_meson freetype freetype.tar.xz -Dharfbuzz=disabled -Dpng=disabled -Dbrotli=disabled -Dbzip2=disabled -Dzlib=system -Dtests=disabled
once fribidi with_meson fribidi fribidi.tar.xz -Ddocs=false -Dbin=false -Dtests=false
if [ $system = windows ]; then text="-Dgdi=enabled -Ddirectwrite=enabled"; else text="-Dcoretext=enabled"; fi
once harfbuzz with_meson harfbuzz harfbuzz.tar.xz -Dfreetype=enabled $text -Dglib=disabled -Dgobject=disabled -Dicu=disabled -Dcairo=disabled -Dtests=disabled -Ddocs=disabled -Dutilities=disabled
if [ $system = windows ]; then text=-Ddirectwrite=enabled; else text=-Dcoretext=enabled; fi
once libass with_meson libass libass.tar.xz -Dfontconfig=disabled $text -Dasm=enabled -Dlibunibreak=disabled -Dtest=disabled
once dav1d with_meson dav1d dav1d.tar.xz -Denable_tools=false -Denable_tests=false
once lcms2 with_meson lcms2 lcms2.tar.gz -Dtests=disabled -Dutils=false
# It uses size_t without asking for it.
patch_rubberband() { sed -i '0,/^#include/s//#include <stddef.h>\n&/' src/common/mathmisc.h; grep -q stddef.h src/common/mathmisc.h; }
once rubberband with_meson rubberband rubberband.tar.bz2 -Dfft=builtin -Dresampler=builtin -Dcmdline=disabled -Djni=disabled -Dladspa=disabled -Dlv2=disabled -Dvamp=disabled -Dtests=disabled
once udfread with_meson udfread udfread.tar.bz2
# Without ICU, whose tables alone take 28 MB.
once libxml2 with_configure libxml2 libxml2.tar.xz --without-python --without-icu --without-lzma --without-zlib --without-iconv --without-http --without-ftp --without-programs
once libbluray with_meson libbluray libbluray.tar.xz -Dbdj_jar=disabled -Denable_tools=false -Dfontconfig=disabled -Dfreetype=enabled -Dlibxml2=enabled -Denable_docs=false -Denable_devtools=false -Denable_examples=false
# It forgets to say that it asks Windows for fonts.
if [ $system = windows ]; then grep -q gdi32 "$root/lib/pkgconfig/libbluray.pc" || sed -i '/^Libs:/ s/$/ -lgdi32/' "$root/lib/pkgconfig/libbluray.pc"; fi
once libdvdread with_configure libdvdread libdvdread.tar.bz2 --disable-apidoc --without-libdvdcss
once libdvdnav with_configure libdvdnav libdvdnav.tar.bz2
once libarchive with_cmake libarchive libarchive.tar.xz -DBUILD_TESTING=OFF -DENABLE_TEST=OFF -DENABLE_TAR=OFF -DENABLE_CPIO=OFF -DENABLE_CAT=OFF -DENABLE_UNZIP=OFF -DENABLE_OPENSSL=OFF -DENABLE_LIBXML2=OFF -DENABLE_EXPAT=OFF -DENABLE_ACL=OFF -DENABLE_XATTR=OFF -DENABLE_ZSTD=OFF -DENABLE_LZ4=OFF -DENABLE_LIBB2=OFF -DENABLE_NETTLE=OFF -DENABLE_ICONV=OFF -DENABLE_MBEDTLS=OFF -DENABLE_CNG=OFF -DENABLE_WERROR=OFF
once uchardet with_cmake uchardet uchardet.tar.xz -DBUILD_BINARY=OFF
once aom with_cmake aom aom.tar.gz -DENABLE_TESTS=0 -DENABLE_TOOLS=0 -DENABLE_EXAMPLES=0 -DENABLE_DOCS=0 -DENABLE_NASM=1 -DCONFIG_PIC=1 -DCONFIG_RUNTIME_CPU_DETECT=1
once libwebp with_configure libwebp libwebp.tar.gz --disable-png --disable-jpeg --disable-tiff --disable-gif --disable-gl --disable-sdl --disable-wic --enable-libwebpmux
once lame with_configure lame lame.tar.gz --disable-frontend --disable-decoder --disable-gtktest
zimg() { unpack zimg zimg; grep -rl "<Windows.h>" src | xargs -r sed -i "s/<Windows.h>/<windows.h>/"; ./autogen.sh; cd "$build"; local file=zimg; tar cf /tmp/zimg.tar -C "$build" zimg; cp /tmp/zimg.tar /work/src/.zimg-$id.tar; with_configure zimg .zimg-$id.tar --disable-testapp --disable-example --disable-unit-test CXXFLAGS="$flags -include exception"; rm /work/src/.zimg-$id.tar; }
once zimg zimg
x264() {
    unpack x264 x264.tar.bz2
    local as=nasm; if [ $arch = aarch64 ]; then as="$CC -c"; fi
    AS=$as CC=$CC AR="$AR" RANLIB=$RANLIB STRIP=$STRIP ./configure --host=$host --prefix="$root" --enable-static --enable-pic --disable-cli --disable-opencl --extra-cflags="$flags" || { tail -30 config.log; exit 1; }
    make -j"$(nproc)"; make install
}
once x264 x264
lua() {
    unpack lua lua.tar.gz; cd src
    if [ $system = windows ]; then own="-DLUA_COMPAT_ALL"; else own="-DLUA_COMPAT_ALL -DLUA_USE_MACOSX"; sed -i 's/#define LUA_USE_READLINE.*//' luaconf.h; fi
    compile lua52 $(ls *.c | grep -vE '^(lua|luac)\.c$')
    cp lua.h luaconf.h lualib.h lauxlib.h "$root/include/"; describe lua5.2 5.2.4 -llua52
}
once lua lua
once libplacebo with_meson libplacebo libplacebo -Dvulkan=disabled -Dopengl=enabled -Dglslang=disabled -Dshaderc=disabled -Dd3d11=disabled -Dlcms=enabled -Dlibdovi=disabled -Dunwind=disabled -Dxxhash=disabled -Ddemos=false -Dtests=false
if [ $system = windows ]; then
    codec_headers() { unpack nv-codec-headers nv-codec-headers.tar.gz; make install PREFIX="$root"; }
    once nv-codec-headers codec_headers
    once openxr with_cmake openxr openxr.tar.gz -DBUILD_API_LAYERS=OFF -DBUILD_TESTS=OFF -DDYNAMIC_LOADER=OFF -DBUILD_WITH_SYSTEM_JSONCPP=OFF -DBUILD_CONFORMANCE_TESTS=OFF -DCMAKE_CXX_FLAGS="$flags -include iterator"
fi

prefix=$root pc_prefix=$root
. /repo/packaging/decoders.sh

codecs() {
    unpack ffmpeg ffmpeg.tar.xz
    # clang brings another C++ library than the one it asks for.
    sed -i 's/-lstdc++/-lc++/g' configure
    # libbluray has a function of the same name.
    sed -i 's/\bdec_init\b/tool_dec_init/g' fftools/*.c fftools/*.h
    local own
    if [ $system = windows ]; then
        own="--target-os=mingw32 --windres=$arch-w64-mingw32-windres --enable-schannel --enable-d3d11va --enable-dxva2 --enable-mediafoundation --enable-ffnvcodec --enable-nvdec --enable-cuvid --enable-nvenc"
    else
        own="--target-os=darwin --enable-securetransport --enable-videotoolbox --enable-audiotoolbox --enable-avfoundation --enable-coreimage --enable-appkit"
    fi
    ./configure --prefix="$root" --enable-cross-compile --arch=$arch --cc=$CC --cxx=$CXX --objcc=$CC --ar=$AR --ranlib=$RANLIB --nm=$NM --strip=$STRIP --pkg-config="$pc" --pkg-config-flags=--static $own \
        --extra-cflags="$flags -I$root/include" --extra-ldflags="-L$root/lib" --extra-libs="-liconv -lc++ ${runtime:-}" \
        --enable-static --disable-shared --disable-debug --disable-doc --disable-ffplay --enable-gpl --enable-version3 --disable-autodetect \
        --enable-iconv --enable-zlib --enable-bzlib --enable-lzma --enable-libxml2 --enable-libdav1d --enable-libaom --enable-libx264 --enable-libmp3lame --enable-libwebp --enable-libzimg \
        --enable-libass --enable-libfreetype --enable-libharfbuzz --enable-libfribidi --enable-libbluray $more_decoders \
        || { tail -30 ffbuild/config.log; exit 1; }
    # The player hands over the arguments itself. Do not read the command line of the process again.
    sed -i 's/HAVE_COMMANDLINETOARGVW 1/HAVE_COMMANDLINETOARGVW 0/' config.h
    make -j"$(nproc)"
    make install
    # Both programs as libraries, so that the player can run them itself. Every name in them gets
    # the program's name in front, since they share many: `main` becomes `ffmpeg_main`.
    local t f objects lead=; [ $system = macos ] && lead=_
    rm -rf tools-in; mkdir tools-in; rm -f "$root/lib/libfftools.a"
    for t in ffmpeg ffprobe; do
        rm -f $t.exe ${t}_g.exe $t ${t}_g
        objects=$(make V=1 ${t}_g$([ $system = windows ] && echo .exe) | tr ' ' '\n' | grep '^fftools/.*\.o$' | grep -v 'fftoolsres' | sort -u)
        $NM --defined-only --extern-only $objects | awk 'NF == 3 { print $3 }' | sort -u | sed "s/^$lead\(.*\)/$lead\1 $lead${t}_\1/" > $t.names
        for f in $objects; do llvm-objcopy --redefine-syms=$t.names "$f" "tools-in/$t-$(echo "$f" | tr / -)"; done
    done
    $AR rcs "$root/lib/libfftools.a" tools-in/*.o
}
once ffmpeg codecs

if [ $system = windows ]; then
    own="-Dwin32-threads=enabled -Dwasapi=enabled -Dd3d11=disabled -Dd3d-hwaccel=enabled -Dd3d9-hwaccel=enabled -Dcuda-hwaccel=enabled -Dcuda-interop=enabled"
else
    own="-Dcoreaudio=enabled -Davfoundation=enabled -Dcocoa=enabled -Dgl-cocoa=enabled -Dvideotoolbox-gl=enabled -Dswift-build=disabled"
fi
# mpv's own way to find the SDK only works on a Mac.
if [ $system = macos ]; then export MACOS_SDK=$sdk MACOS_SDK_VERSION=$(basename "$(realpath "$sdk")" | grep -oE '[0-9]+(\.[0-9]+)*'); fi
# One of its filters uses this file, which it only builds together with its own Direct3D output.
patch_mpv() {
    patch -p1 < /repo/packaging/mpv-dolby-vision.patch
    if [ $system = macos ]; then
        # It looks for a static iconv only. On a Mac that library is part of the system.
        sed -i "s/^iconv = dependency('iconv'.*/iconv = declare_dependency(link_args: '-liconv')/" meson.build
        grep -q "^iconv = declare_dependency" meson.build
        # The SDK has this function, but Macs older than macOS 27 do not.
        sed -i "s/^features += {'pipe2': .*/features += {'pipe2': false and cc.has_function('pipe2',/" meson.build
        grep -q "'pipe2': false" meson.build
        # Its clipboard, media keys and menu are written in Swift, which is not here. The player has
        # its own.
        sed -i "/'osdep\/mac\/app_bridge.m',/ s/,$/)/; /'player\/clipboard\/clipboard-mac.m')/d" meson.build
        sed -i '/^#if HAVE_COCOA$/ s/$/ \&\& HAVE_SWIFT/' player/clipboard/clipboard.c player/main.c input/input.c
        grep -q "app_bridge.m')$" meson.build
        return
    fi
    sed -i "s|'video/filter/vf_d3d11vpp.c'|'video/filter/vf_d3d11vpp.c', 'video/out/gpu/d3d11_helpers.c'|" meson.build
    grep -q "vf_d3d11vpp.c', 'video/out/gpu/d3d11_helpers.c'" meson.build
}
once mpv with_meson mpv mpv.tar.gz -Dauto_features=disabled -Dcplayer=false -Dlibmpv=true -Dbuild-date=false -Dlua=lua5.2 -Dgl=enabled -Dplain-gl=enabled $own \
    -Ddvdnav=enabled -Dlibbluray=enabled -Dlcms2=enabled -Dlibarchive=enabled -Dlibavdevice=enabled -Drubberband=enabled -Duchardet=enabled -Dzimg=enabled -Dzlib=enabled -Diconv=enabled -Dvector=enabled

# The player.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' /repo/Cargo.toml | head -1)
name=topplayer-$version-$system-$arch out=/work/out
mkdir -p $out
up=$(echo $target | tr 'a-z-' 'A-Z_') low=${target//-/_}
export CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/$id/cargo
export CARGO_TARGET_${up}_LINKER=$CC CC_$low=$CC CXX_$low=$CXX AR_$low=$AR
export RUSTFLAGS="-L native=$root/lib --remap-path-prefix=/repo=. --remap-path-prefix=/work=."
every="-lmpv -lfftools $($pc --libs mpv libavformat libavcodec libavfilter libavdevice libavutil | tr ' ' '\n' | grep -v '^-L' | awk '!/^-l/ || !seen[$0]++' | tr '\n' ' ')"
if [ $system = windows ]; then
    IFS=. read -r a b c <<< "$version"
    sed "s/@VERSION@/$version/g; s/@NUMBERS@/$a,$b,$c,0/" /repo/packaging/cross/topplayer.rc > $build/topplayer.rc
    $arch-w64-mingw32-windres -I /repo/packaging -I /repo/packaging/cross "$build/topplayer.rc" -O coff -o "$build/resources.o"
    # Nothing but Windows' own libraries may stay outside.
    export RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static -C link-arg=-static" TOPPLAYER_LINK="$build/resources.o -Wl,-Bstatic $every -lc++ -lwinpthread -lunwind"
else
    export RUSTFLAGS="$RUSTFLAGS -C link-arg=-Wl,-dead_strip" TOPPLAYER_LINK="${every//-lstdc++/} -framework MediaPlayer -framework IOSurface -lc++ $runtime"
fi
cd /repo
# cargo does not notice when one of the libraries is new.
if [ -n "$(find "$stamps" -newer "$CARGO_TARGET_DIR/$target/release/topplayer$([ $system = windows ] && echo .exe)" -type f 2>/dev/null)" ]; then
    cargo clean --release --target $target -p topplayer
fi
cargo build --locked --release --target $target -p topplayer
cargo test --locked --release --target $target -p topplayer --no-run 2>&1 | grep -E "^error" -A9 || true

done_dir=$CARGO_TARGET_DIR/$target/release
if [ $system = windows ]; then
    $arch-w64-mingw32-strip -o $build/topplayer.exe $done_dir/topplayer.exe
    llvm-readobj --coff-imports $build/topplayer.exe | sed -n 's/^  Name: //p' | sort -fu > $build/needs.txt
    if grep -viE '^(api-ms-win-.*|kernel32|user32|gdi32|advapi32|shell32|ole32|oleaut32|ntdll|bcrypt.*|crypt32|ncrypt|secur32|ws2_32|opengl32|imm32|dwmapi|uxtheme|winmm|shlwapi|version|setupapi|cfgmgr32|hid|xinput.*|dwrite|d2d1|d3d9|d3d11|dxgi|dxva2|avrt|mf.*|evr|psapi|avicap32|avifil32|comctl32|comdlg32|propsys|powrprof|iphlpapi|userenv|rpcrt4|normaliz|usp10|runtimeobject|combase|uiautomationcore|bcryptprimitives|strmiids|vfw32|pathcch|ucrtbase)\.dll$' $build/needs.txt; then
        echo "The file above is not part of Windows, and should be inside." >&2
        exit 1
    fi
else
    app=$build/TopPlayer.app
    rm -rf "${build:?}/TopPlayer.app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    llvm-strip -x -o "$app/Contents/MacOS/topplayer" $done_dir/topplayer
    cp /repo/packaging/icons/topplayer.icns "$app/Contents/Resources/"
    sed "s/@VERSION@/$version/g" /repo/packaging/cross/Info.plist > "$app/Contents/Info.plist"
    printf 'APPL????' > "$app/Contents/PkgInfo"
    # Nothing but the Mac's own libraries may stay outside, and no function that older ones lack.
    if llvm-objdump --macho --dylibs-used $done_dir/topplayer | tail -n +2 | grep -vE '^\s*(/System/Library/Frameworks/|/usr/lib/)'; then
        echo "The library above is not part of macOS, and should be inside." >&2
        exit 1
    fi
    if llvm-nm -m -u $done_dir/topplayer | grep 'weak external .*(from libSystem)'; then
        echo "The function above is missing in macOS $MACOSX_DEPLOYMENT_TARGET." >&2
        exit 1
    fi
    # Macs refuse programs without any signature. This one names nobody.
    rcodesign sign "$app"
    rm -f $out/$name.zip; (cd $build && zip -qry $out/$name.zip TopPlayer.app)
fi
# The license texts of everything inside, to hand out together with the file.
{
    echo "TopPlayer $version holds the software below. TopPlayer itself: GPL-3.0-only."
    echo "Sources: packaging/cross/sources.txt, packaging/static/sources.txt and packaging/cross/build.sh."
    for f in LICENSE crates/app/fonts/OFL.txt crates/mvc/vendor/edge264/LICENSE_BSD.txt; do printf '\n\n==== %s ====\n\n' "$f"; cat "/repo/$f"; done
    find "$build" -maxdepth 2 -type f \( -iname 'COPYING*' -o -iname 'LICENSE*' -o -name COPYRIGHT -o -name readme.txt -path '*iconv*' \) | sort | while read -r f; do printf '\n\n==== %s ====\n\n' "${f#"$build"/}"; cat "$f"; done
    printf '\n\n==== lua ====\n\n'; sed -n '/Copyright (C)/,$p' "$build/lua/src/lua.h"
    printf '\n\n==== zlib ====\n\n'; sed -n '1,30p' "$build/zlib/zlib.h"
} > $out/topplayer-$version-$system-licenses.txt
if [ $system = windows ]; then
    bash /repo/packaging/windows/types.sh > $build/types.nsh
    makensis -V2 -WX -INPUTCHARSET UTF8 -DVERSION=$version -DNUMBERS="${version//[^0-9.]/}.0" -DARCH=$arch -DPROGRAM=$build/topplayer.exe -DLICENSES=$out/topplayer-$version-$system-licenses.txt \
        -DTYPES=$build/types.nsh -DOUT=$out/$name-setup.exe /repo/packaging/windows/installer.nsi
fi
