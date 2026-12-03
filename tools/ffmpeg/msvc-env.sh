# Source this in Git Bash or an MSYS2 shell on Windows before tools/ffmpeg/build.sh (native windows-x64 target):
#
#   source tools/ffmpeg/msvc-env.sh
#   OVE_FFMPEG_OPENH264=0 tools/ffmpeg/build.sh --out "$PWD/tools/ffmpeg/out/windows-x64"
#
# It loads the MSVC x64 developer environment (vcvars64.bat from the newest Visual Studio or Build Tools with the C++
# workload) into this shell, and puts the build tools on PATH: GNU make, nasm, pkg-config, ninja, cmake and meson.
# Tools come from these places, first match wins:
#   - already on PATH (a full MSYS2 install with `pacman -S make nasm pkgconf`);
#   - the tools that vcpkg downloads into $VCPKG_ROOT/downloads/tools (nasm, ninja, cmake, meson, pkgconf; vcpkg
#     fetches them when it builds dav1d, libvpx and opus);
#   - OVE_BUILD_TOOLS_DIR/msys-make/root/usr/bin for GNU make: Git for Windows has no make, so unpack MSYS2's
#     make package there (it runs on Git's own msys-2.0.dll).
# Prints what is still missing and returns non-zero in that case.

_ove_msvc_main() {
  local vcpkg vswhere vs vcvars bat line missing tool d
  vcpkg="$(cygpath -u "${VCPKG_ROOT:-${VCPKG_INSTALLATION_ROOT:-C:/vcpkg}}")"
  vswhere="/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
  vs=""
  if [ -x "$vswhere" ]; then
    vs="$("$vswhere" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 \
      -property installationPath | tr -d '\r' | head -1)"
  fi
  if [ -z "$vs" ]; then
    for d in "/c/Program Files/Microsoft Visual Studio/2022/"* "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*; do
      if [ -f "$d/VC/Auxiliary/Build/vcvars64.bat" ]; then vs="$d"; break; fi
    done
  fi
  vcvars="$(cygpath -w "$vs/VC/Auxiliary/Build/vcvars64.bat" 2>/dev/null)"
  if [ -z "$vs" ] || [ ! -f "$(cygpath -u "$vcvars")" ]; then
    echo "msvc-env: no Visual Studio with the C++ x64 tools found" >&2
    return 1
  fi

  # cmd runs vcvars64.bat and prints the resulting environment; take over what the compiler and linker read.
  bat="$(mktemp -d)/vcvars.bat"
  printf '@echo off\r\ncall "%s" >nul\r\nset\r\n' "$vcvars" > "$bat"
  while IFS= read -r line; do
    line="${line%$'\r'}"
    case "$line" in
      PATH=*) export PATH="$(cygpath -u -p "${line#PATH=}"):$PATH" ;;
      INCLUDE=* | LIB=* | LIBPATH=* | VCINSTALLDIR=* | VCToolsInstallDir=* | VCToolsVersion=* | VCToolsRedistDir=* | \
        WindowsSdkDir=* | WindowsSdkVersion=* | WindowsSDKLibVersion=* | UCRTVersion=* | UniversalCRTSdkDir=* | \
        VSINSTALLDIR=* | VisualStudioVersion=* | Platform=* | VSCMD_ARG_TGT_ARCH=*)
        export "${line%%=*}=${line#*=}" ;;
    esac
  done < <(cmd //c "$(cygpath -w "$bat")" 2>/dev/null)
  rm -rf "$(dirname "$bat")"

  # Build tools, in order of preference (see above).
  d="${OVE_BUILD_TOOLS_DIR:-$LOCALAPPDATA/OpenVideoEditor-dev/buildtools}"
  d="$(cygpath -u "$d")/msys-make/root/usr/bin"
  if ! command -v make >/dev/null && [ -x "$d/make.exe" ]; then export PATH="$PATH:$d"; fi
  for d in "$vcpkg"/downloads/tools/nasm/nasm-* "$vcpkg"/downloads/tools/ninja-* \
    "$vcpkg"/downloads/tools/cmake-*/cmake-*/bin "$vcpkg"/downloads/tools/msys2/*/mingw64/bin; do
    if [ -d "$d" ]; then export PATH="$PATH:$d"; fi
  done
  # meson ships in vcpkg as meson.py; run it with vcpkg's Python (or python3 on PATH).
  if ! command -v meson >/dev/null; then
    local py="" p wrap
    for p in "$vcpkg"/downloads/tools/python/python-*/python.exe; do if [ -f "$p" ]; then py="$p"; fi; done
    py="${py:-$(command -v python3 || command -v python)}"
    for d in "$vcpkg"/downloads/tools/meson-*; do
      if [ -f "$d/meson.py" ] && [ -n "$py" ]; then
        wrap="$(cygpath -u "${OVE_BUILD_TOOLS_DIR:-$LOCALAPPDATA/OpenVideoEditor-dev/buildtools}")/meson-wrapper"
        mkdir -p "$wrap"
        printf '#!/usr/bin/env bash\nexec "%s" "%s" "$@"\n' "$py" "$d/meson.py" > "$wrap/meson"
        chmod +x "$wrap/meson"
        export PATH="$PATH:$wrap"
        break
      fi
    done
  fi

  missing=""
  for tool in cl nmake make nasm pkg-config ninja cmake meson; do
    command -v "$tool" >/dev/null || missing="$missing $tool"
  done
  if [ -n "$missing" ]; then
    echo "msvc-env: still missing:$missing" >&2
    return 1
  fi
  echo "msvc-env: MSVC $VCToolsVersion ($vs), $(make --version | head -1), nasm $(nasm -v | cut -d' ' -f3)"
}
_ove_msvc_main
_ove_msvc_rc=$?
unset -f _ove_msvc_main
return $_ove_msvc_rc 2>/dev/null || exit $_ove_msvc_rc
