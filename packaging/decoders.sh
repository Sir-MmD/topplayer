# Decoders that ffmpeg does not have itself. Both build scripts read this file: static/inside.sh and
# cross/inside.sh, which bring their own `once`, `unpack`, `with_meson`, `with_cmake` and
# `with_configure`. `$prefix` is where the libraries end up, and `$pc_prefix` how pkg-config calls it.

# JPEG XL pictures and animations.
once highway with_cmake highway highway.tar.gz -DBUILD_TESTING=OFF -DHWY_ENABLE_TESTS=OFF -DHWY_ENABLE_EXAMPLES=OFF -DHWY_ENABLE_CONTRIB=OFF
once brotli with_cmake brotli brotli.tar.gz -DBROTLI_DISABLE_TESTS=ON -DBROTLI_BUILD_TOOLS=OFF
jxl() {
    with_cmake libjxl libjxl.tar.gz -DBUILD_TESTING=OFF -DJPEGXL_ENABLE_TOOLS=OFF -DJPEGXL_ENABLE_DOXYGEN=OFF -DJPEGXL_ENABLE_MANPAGES=OFF -DJPEGXL_ENABLE_BENCHMARK=OFF -DJPEGXL_ENABLE_EXAMPLES=OFF \
        -DJPEGXL_ENABLE_JNI=OFF -DJPEGXL_ENABLE_SJPEG=OFF -DJPEGXL_ENABLE_OPENEXR=OFF -DJPEGXL_ENABLE_SKCMS=OFF -DJPEGXL_ENABLE_TCMALLOC=OFF -DJPEGXL_BUNDLE_LIBPNG=OFF \
        -DJPEGXL_FORCE_SYSTEM_BROTLI=ON -DJPEGXL_FORCE_SYSTEM_LCMS2=ON -DJPEGXL_FORCE_SYSTEM_HWY=ON
    # Whoever links a static copy has to know that it is one.
    sed -i 's/^Cflags:.*/& -DJXL_STATIC_DEFINE -DJXL_THREADS_STATIC_DEFINE/' "$prefix"/lib/pkgconfig/libjxl*.pc
}
once libjxl jxl
# Bluetooth's sound format.
once liblc3 with_meson liblc3 liblc3.tar.gz -Dtools=false -Dpython=false
# MPEG-5 EVC. Its build puts the static library in a folder of its own.
xevd() {
    unpack xevd xevd.tar.gz
    sed -i 's/-Werror//; s/ -static"/"/' CMakeLists.txt
    # Without the commands for its shared library, some of which take two lines.
    perl -0pi -e 's/^[ \t]*\w+\s*\([^()]*_dynamic[^()]*\)\n//mg' src_main/CMakeLists.txt
    sed -i '/add_subdirectory(app)/d' CMakeLists.txt
    here_cmake
    if [ -e "$prefix/lib/xevd/libxevd.a" ]; then mv "$prefix/lib/xevd/libxevd.a" "$prefix/lib/"; fi
    sed -i 's/^Cflags:.*/& -DXEVD_STATIC_DEFINE/' "$prefix/lib/pkgconfig/xevd.pc"
}
once xevd xevd
# AVS3, the format of Chinese television.
avs3() {
    unpack uavs3d uavs3d.tar.gz
    # It counts git commits for its version.
    sed -i 's/^VER_L=.*/VER_L=0/; s/^VER_R=.*/VER_R=0/; s/^VER_SHA1=.*/VER_SHA1=release/' version.sh
    sed -i '/uavs3dec/d; /^if (NOT MSVC)/,/^endif()/d' CMakeLists.txt
    # Windows has no such note on its functions.
    if [ "${system:-}" = windows ]; then sed -i '/^ *\.type /d' source/decore/arm64/def_arm64.S; fi
    here_cmake -DCOMPILE_10BIT=1
}
once uavs3d avs3
# Japanese and European television subtitles.
once libaribcaption with_cmake libaribcaption libaribcaption.tar.gz -DARIBCC_BUILD_TESTS=OFF -DARIBCC_SHARED_LIBRARY=OFF
teletext() {
    unpack zvbi zvbi.tar.gz
    # Only the library, not the programs that come with it.
    sed -i 's/^SUBDIRS = \\$/SUBDIRS = m4 src\nunused = \\/; s/^SUBDIRS += /unused += /' Makefile.am
    sed -i '/^AC_FUNC_MALLOC/d; /^AC_FUNC_REALLOC/d' configure.ac
    NOCONFIGURE=1 ./autogen.sh
    # Two of its rules use the same file on the way, so one after the other.
    jobs=1 here_configure --disable-dvb --disable-bktr --disable-v4l --disable-proxy --disable-nls --disable-tests --disable-examples --without-x --without-doxygen
}
once zvbi teletext
# Music of old computers and consoles.
once gme with_cmake gme gme.tar.gz -DGME_BUILD_SHARED=OFF -DGME_BUILD_STATIC=ON -DGME_BUILD_TESTING=OFF -DGME_BUILD_EXAMPLES=OFF
once openmpt with_configure openmpt openmpt.tar.gz --disable-openmpt123 --disable-examples --disable-tests --disable-doxygen-doc --without-mpg123 --without-ogg --without-vorbis --without-vorbisfile \
    --without-portaudio --without-portaudiocpp --without-pulseaudio --without-sndfile --without-flac --without-sdl2
# JPEG XS, for studios.
jpegxs() {
    with_cmake svtjpegxs svtjpegxs.tar.gz -DBUILD_APPS=OFF -DBUILD_TESTING=OFF -DJPEGXS_LTO=OFF
    # It works out its folder from the place of this file, which goes wrong inside another system's root.
    sed -i "s|^prefix=.*|prefix=$pc_prefix|" "$prefix/lib/pkgconfig/SvtJpegxs.pc"
}
once svtjpegxs jpegxs

more_decoders="--enable-libjxl --enable-liblc3 --enable-libxevd --enable-libuavs3d --enable-libaribcaption --enable-libzvbi --enable-libgme --enable-libopenmpt --enable-libsvtjpegxs"
