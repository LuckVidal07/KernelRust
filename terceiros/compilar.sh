#!/bin/bash
# Refaz dxgi.dll e wined3d.dll: o código do Wine 10 do Ubuntu, com o vkd3d 2.1 no lugar da
# versão que vem nele e a alteração de dxgi-rotacao.patch. Veja LEIAME.md.
#
# Uso, no Ubuntu 24.04: terceiros/compilar.sh PASTA-VAZIA
# Pacotes: autoconf automake bison flex libtool gcc make mingw-w64 mingw-w64-tools khronos-api
# libvulkan-dev libxml-libxml-perl libxml-xpath-perl spirv-headers python3 xz-utils
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:?diga uma pasta vazia}
mkdir -p "$work"
cd "$work"
pool=https://archive.ubuntu.com/ubuntu/pool/universe
export SOURCE_DATE_EPOCH=1774342080

get() {
    curl -fsSo "$2" "$1"
    echo "$3  $2" | sha256sum -c --quiet
}
get "$pool/w/wine/wine_10.0~repack.orig.tar.xz" wine.tar.xz \
    e87ff2971c9b2e79fc63341f044d7513e66f3c3782b49609746428caa87c6ee6
get "$pool/w/wine/wine_10.0~repack-12ubuntu1.debian.tar.xz" debian.tar.xz \
    7f1504f1dc5b7ad41eb1b426384c7580f2271810d73d4cc1c200ea05c418dc5d
get "$pool/w/wine/wine-common_10.0~repack-12ubuntu1_all.deb" wine-common.deb \
    7033c15ca540427e9ea3936c1e6e34e4fcda904e7b5066ba66983ab7d36120c2
get "$pool/v/vkd3d/vkd3d_2.1+ds.orig.tar.xz" vkd3d.tar.xz \
    475fa93a5d1e2a8506e1a3c4ca0678de5d934fcf2d9fbbf697d1f93eaa2e7e46
tar xf wine.tar.xz
tar xf vkd3d.tar.xz
wine=$work/wine-10.0
vkd3d=$work/vkd3d-2.1

# Do vkd3d, a configuração só gera os cabeçalhos; quem o compila é o Wine.
mkdir -p inc lib vkd3d-build
for d in vulkan vk_video spirv; do ln -sfn /usr/include/$d inc/$d; done
printf 'LIBRARY vulkan-1.dll\nEXPORTS\nvkGetInstanceProcAddr\n' > vulkan.def
x86_64-w64-mingw32-dlltool -d vulkan.def -l lib/libvulkan-1.a
(cd "$vkd3d" && autoreconf -fi)
(
    cd vkd3d-build
    "$vkd3d/configure" --host=x86_64-w64-mingw32 WIDL=x86_64-w64-mingw32-widl \
        --disable-shared --enable-static --disable-tests --disable-demos \
        CPPFLAGS="-I$work/inc" LDFLAGS="-L$work/lib"
    make -j"$(nproc)" all
)

# O Wine, com as alterações do Ubuntu e os arquivos que ele gera antes de compilar.
cd "$wine"
tar xf ../debian.tar.xz
grep -v '^#' debian/patches/series | while read -r p; do
    [ -z "$p" ] || patch -s -p1 --no-backup-if-mismatch < "debian/patches/$p"
done
patch -p1 < "$here/dxgi-rotacao.patch"
./tools/make_requests
./tools/make_specfiles
(cd dlls/dsound && ./make_fir)
(cd dlls/opengl32 && ./make_opengl)
(cd dlls/winevulkan && ./make_vulkan -x /usr/share/vulkan/registry/vk.xml -X /usr/share/vulkan/registry/video.xml)
ln -sf /usr/share/misc/config.{sub,guess} tools
awk '/^\tln -sf ..\/..\/dlls/' debian/rules | sh

# O vkd3d novo no lugar do antigo.
into=$wine/libs/vkd3d
cp "$vkd3d"/libs/vkd3d/*.[ch] "$into/libs/vkd3d/"
cp "$vkd3d"/libs/vkd3d-common/*.c "$into/libs/vkd3d-common/"
cp "$vkd3d"/libs/vkd3d-shader/*.[chly] "$into/libs/vkd3d-shader/"
cp "$vkd3d"/include/vkd3d*.h ../vkd3d-build/include/vkd3d_*.h "$into/include/"
cp "$vkd3d"/include/private/*.h ../vkd3d-build/include/private/*.h "$into/include/private/"
cp -rL /usr/include/vulkan/*.h "$into/include/vulkan/"
cp -rL /usr/include/vk_video /usr/include/spirv "$into/include/"
# Aqui ele é parte da wined3d.dll, e não uma DLL.
sed -i 's/__declspec(dll\(im\|ex\)port)//' "$into/include/vkd3d_types.h"
cat > "$into/config.h" <<'H'
#define PACKAGE_NAME "vkd3d"
#define PACKAGE_STRING "vkd3d 2.1"
#define PACKAGE_VERSION "2.1"
#define PATH_MAX 1024
#define SONAME_LIBVULKAN "vulkan-1.dll"
#define HAVE_ATOMIC_EXCHANGE_N 1
#define HAVE_BUILTIN_ADD_OVERFLOW 1
#define HAVE_BUILTIN_CLZ 1
#define HAVE_BUILTIN_CTZ 1
#define HAVE_BUILTIN_POPCOUNT 1
#define HAVE_SYNC_ADD_AND_FETCH 1
#define HAVE_SYNC_BOOL_COMPARE_AND_SWAP 1
#define HAVE_SPIRV_UNIFIED1_SPIRV_H 1
#define HAVE_SPIRV_UNIFIED1_GLSL_STD_450_H 1
H
# Os dois definem os mesmos identificadores de interface, com os mesmos valores.
sed -i 's/^EXTRAINCL = .*/&\nEXTRADLLFLAGS = -Wl,--allow-multiple-definition/' dlls/wined3d/Makefile.in
autoreconf -f

mkdir -p ../wine-build/nls
cd ../wine-build
dpkg-deb --fsys-tarfile ../wine-common.deb | tar x --strip-components=5 -C nls ./usr/share/wine/nls
# As tabelas do Unicode não são geradas, porque estas DLLs não as usam: os arquivos que faltam
# ficam vazios, só para que o Makefile possa ser escrito.
touch_missing() {
    local file list
    while true; do
        file=$( (./config.status Makefile 2>&1 || true) | sed -n 's/.*open \(.*\) : No such file.*/\1/p')
        [ -n "$file" ] || break
        list=$(grep -rlE --include=Makefile.in "(^|[[:space:]])${file//./\\.}([[:space:]]|\$)" "$wine/dlls" "$wine/programs")
        for m in $list; do
            mkdir -p "$(dirname "$(dirname "$m")/$file")"
            [ -e "$(dirname "$m")/$file" ] || : > "$(dirname "$m")/$file"
        done
    done
}
"$wine/configure" --enable-archs=x86_64 --enable-win64 --disable-tests --without-x \
    --without-freetype --without-vulkan --without-opengl --with-mingw CFLAGS=-O2 \
    CROSSCFLAGS="-O2 -ffile-prefix-map=$work=." || touch_missing
for name in dxgi wined3d; do
    make -j"$(nproc)" dlls/$name/x86_64-windows/$name.dll
    x86_64-w64-mingw32-strip -o "$work/$name.dll" dlls/$name/x86_64-windows/$name.dll
done
sha256sum "$work"/*.dll
