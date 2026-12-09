#!/usr/bin/env bash
# Install the reverse-engineering toolchain into ./tools (gitignored).
# No sudo required. Re-runnable.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TOOLS="$ROOT/tools"
BIN="$TOOLS/bin"
mkdir -p "$TOOLS" "$BIN"

LIBORBIS_COMMIT=643477263b2644e0803e0f58b8726ea4e3f3b7d4
PS4_UNFSELF_COMMIT=794ed5460ea6d82def0ed661d05d8171fa09ce1b
GHIDRA_VERSION=12.2
GHIDRA_ZIP="ghidra_${GHIDRA_VERSION}_PUBLIC_20261016.zip"
GHIDRA_URL="https://github.com/NationalSecurityAgency/ghidra/releases/download/Ghidra_${GHIDRA_VERSION}_build/${GHIDRA_ZIP}"
JDK_TAR="OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"
JDK_URL="https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/${JDK_TAR}"
SEVENZ_URL="https://www.7-zip.org/a/7z2301-linux-x64.tar.xz"

say() { printf '[setup] %s\n' "$*"; }

# --- native unpacking -------------------------------------------------------
if [ ! -d "$TOOLS/LibOrbisPkg/.git" ]; then
  say "cloning LibOrbisPkg"
  git clone --quiet https://github.com/maxton/LibOrbisPkg.git "$TOOLS/LibOrbisPkg"
  git -C "$TOOLS/LibOrbisPkg" checkout --quiet "$LIBORBIS_COMMIT"
else
  say "LibOrbisPkg present"
fi
# The upstream Core projects target netcoreapp3.0. Retarget to the installed SDK.
sed -i 's#<TargetFramework>netcoreapp3.0</TargetFramework>#<TargetFramework>net10.0</TargetFramework>#' \
  "$TOOLS/LibOrbisPkg/LibOrbisPkg.Core/LibOrbisPkg.Core.csproj" \
  "$TOOLS/LibOrbisPkg/PkgTool.Core/PkgTool.Core.csproj"
say "building LibOrbisPkg.Core"
dotnet build "$TOOLS/LibOrbisPkg/LibOrbisPkg.Core/LibOrbisPkg.Core.csproj" -c Release --nologo >/dev/null

if [ ! -d "$TOOLS/ps4_unfself/.git" ]; then
  say "cloning ps4_unfself"
  git clone --quiet https://github.com/SocraticBliss/ps4_unfself.git "$TOOLS/ps4_unfself"
  git -C "$TOOLS/ps4_unfself" checkout --quiet "$PS4_UNFSELF_COMMIT"
else
  say "ps4_unfself present"
fi
ln -sf "$TOOLS/ps4_unfself/ps4_unfself.py" "$BIN/ps4_unfself"

# --- JDK + Ghidra -----------------------------------------------------------
if ! "$TOOLS/jdk/bin/java" -version 2>&1 | grep -q '"25\.'; then
  say "downloading Temurin JDK 25"
  rm -rf "$TOOLS/jdk"
  curl -L --fail --retry 3 -o "$TOOLS/$JDK_TAR" "$JDK_URL"
  tar -xzf "$TOOLS/$JDK_TAR" -C "$TOOLS"
  mv "$TOOLS"/jdk-25* "$TOOLS/jdk"
  rm -f "$TOOLS/$JDK_TAR"
else
  say "JDK present"
fi

if [ ! -x "$TOOLS/ghidra/support/analyzeHeadless" ]; then
  say "downloading Ghidra ${GHIDRA_VERSION}"
  curl -L --fail --retry 3 -o "$TOOLS/$GHIDRA_ZIP" "$GHIDRA_URL"
  unzip -q "$TOOLS/$GHIDRA_ZIP" -d "$TOOLS"
  mv "$TOOLS/ghidra_${GHIDRA_VERSION}_PUBLIC" "$TOOLS/ghidra"
  rm -f "$TOOLS/$GHIDRA_ZIP"
else
  say "Ghidra present"
fi
cat > "$BIN/ghidra" <<WRAP
#!/usr/bin/env bash
export JAVA_HOME="$TOOLS/jdk"
exec "$TOOLS/ghidra/support/analyzeHeadless" "\$@"
WRAP
cat > "$BIN/ghidra-gui" <<WRAP
#!/usr/bin/env bash
export JAVA_HOME="$TOOLS/jdk"
exec "$TOOLS/ghidra/ghidraRun" "\$@"
WRAP
chmod +x "$BIN/ghidra" "$BIN/ghidra-gui"

# --- 7-Zip ----------------------------------------------------------------
if [ ! -x "$TOOLS/7zz-bin" ]; then
  say "downloading 7-Zip"
  curl -L --fail --retry 3 -o "$TOOLS/7z.tar.xz" "$SEVENZ_URL"
  tar -xJf "$TOOLS/7z.tar.xz" -C "$TOOLS"
  mv "$TOOLS/7zz" "$TOOLS/7zz-bin"
  rm -f "$TOOLS/7z.tar.xz"
  ln -sf "$TOOLS/7zz-bin" "$BIN/7zz"
else
  say "7-Zip present"
fi

# --- Python helpers (user-local; Ubuntu marks system Python externally managed)
say "installing python helpers"
python3 -m pip install --user --break-system-packages --quiet \
  lz4 xxhash pyelftools capstone 2>&1 | tail -5 || say "pip helper install failed (optional)"

say "done. Add $BIN to PATH if desired."
