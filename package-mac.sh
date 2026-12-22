#!/usr/bin/env bash
# 在 macOS 上把 PicViewer 打成 .app，并压缩成 zip。
# 图标使用 assets/picviewer.svg，和 deb 包是同一张图片查看器图。
# 用法：./package-mac.sh
# 产物：dist/PicViewer.app
#       dist/PicViewer_<版本>_macos_<架构>.zip
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$root"

if [ "$(uname -s)" != "Darwin" ]; then
  printf 'package-mac.sh 只能在 macOS 上运行。\n' >&2
  exit 1
fi

for cmd in cargo python3 qlmanage sips iconutil ditto; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    printf '缺少工具：%s\n' "$cmd" >&2
    exit 1
  fi
done

version=$(awk -F '"' '/^version = / { print $2; exit }' "$root/Cargo.toml")
if [ -z "$version" ]; then
  printf '无法从 Cargo.toml 读取版本号\n' >&2
  exit 1
fi

arch=$(uname -m)
svg="$root/assets/picviewer.svg"
if [ ! -f "$svg" ]; then
  printf '找不到图标：%s\n' "$svg" >&2
  exit 1
fi

# 清空 dist 里的全部内容，但保留目录本身。
clean_dist() {
  mkdir -p "$root/dist"
  find "$root/dist" -mindepth 1 -delete
}

clean_dist
printf '正在编译发布版本…\n'
cargo build --release --locked
bin="$root/target/release/picviewer"

app="$root/dist/PicViewer.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

install -m 0755 "$bin" "$app/Contents/MacOS/picviewer"
strip -x "$app/Contents/MacOS/picviewer" 2>/dev/null || true

# 先栅格化最大尺寸，再缩小，避免每个尺寸都重新渲染。
icon_tmp=$(mktemp -d)
trap 'rm -rf "$icon_tmp"' EXIT
qlmanage -t -s 1024 -o "$icon_tmp" "$svg" >/dev/null
rendered="$icon_tmp/picviewer.svg.png"
master="$icon_tmp/icon.png"
if [ ! -f "$rendered" ]; then
  printf '无法从 SVG 生成图标\n' >&2
  exit 1
fi
python3 "$root/assets/mac_icon.py" "$rendered" "$master"

iconset="$icon_tmp/AppIcon.iconset"
mkdir -p "$iconset"
# 名称和像素尺寸是 iconutil 要求的对应关系。
render_size() {
  name=$1
  size=$2
  sips -z "$size" "$size" "$master" --out "$iconset/$name" >/dev/null
}
render_size icon_16x16.png 16
render_size icon_16x16@2x.png 32
render_size icon_32x32.png 32
render_size icon_32x32@2x.png 64
render_size icon_128x128.png 128
render_size icon_128x128@2x.png 256
render_size icon_256x256.png 256
render_size icon_256x256@2x.png 512
render_size icon_512x512.png 512
render_size icon_512x512@2x.png 1024
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>PicViewer</string>
  <key>CFBundleExecutable</key>
  <string>picviewer</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.picviewer.app</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>PicViewer</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$version</string>
  <key>CFBundleVersion</key>
  <string>$version</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.photography</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Image</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.jpeg</string>
        <string>public.png</string>
        <string>com.compuserve.gif</string>
        <string>org.webmproject.webp</string>
        <string>com.microsoft.bmp</string>
        <string>public.tiff</string>
        <string>com.microsoft.ico</string>
        <string>com.truevision.tga-image</string>
        <string>public.avif</string>
        <string>public.pbm</string>
        <string>public.radiance</string>
        <string>com.ilm.openexr-image</string>
        <string>com.microsoft.dds</string>
        <string>com.picviewer.jfif-image</string>
        <string>com.picviewer.qoi-image</string>
        <string>com.picviewer.pnm-image</string>
        <string>com.picviewer.farbfeld-image</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>jpg</string>
        <string>jpeg</string>
        <string>jpe</string>
        <string>jfif</string>
        <string>png</string>
        <string>gif</string>
        <string>webp</string>
        <string>bmp</string>
        <string>dib</string>
        <string>tif</string>
        <string>tiff</string>
        <string>ico</string>
        <string>tga</string>
        <string>qoi</string>
        <string>pnm</string>
        <string>ppm</string>
        <string>pgm</string>
        <string>pbm</string>
        <string>hdr</string>
        <string>exr</string>
        <string>dds</string>
        <string>ff</string>
        <string>avif</string>
      </array>
    </dict>
  </array>
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.picviewer.jfif-image</string>
      <key>UTTypeDescription</key>
      <string>JFIF image</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.jpeg</string>
        <string>public.image</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>jfif</string>
        </array>
        <key>public.mime-type</key>
        <string>image/jpeg</string>
      </dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.picviewer.qoi-image</string>
      <key>UTTypeDescription</key>
      <string>Quite OK Image</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.image</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>qoi</string>
        </array>
        <key>public.mime-type</key>
        <string>image/qoi</string>
      </dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.picviewer.pnm-image</string>
      <key>UTTypeDescription</key>
      <string>Portable anymap image</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.image</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>pnm</string>
        </array>
        <key>public.mime-type</key>
        <string>image/x-portable-anymap</string>
      </dict>
    </dict>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>com.picviewer.farbfeld-image</string>
      <key>UTTypeDescription</key>
      <string>Farbfeld image</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.image</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>ff</string>
        </array>
        <key>public.mime-type</key>
        <string>image/x-farbfeld</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>
EOF
printf 'APPL????' > "$app/Contents/PkgInfo"

if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$app"
fi

# 让本机立刻看到新的图片类型声明。用户把应用拖进“应用程序”并打开一次后，系统也会自动登记。
lsregister="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [ -x "$lsregister" ]; then
  "$lsregister" -f "$app" >/dev/null
fi

zip="$root/dist/PicViewer_${version}_macos_${arch}.zip"
ditto -c -k --keepParent "$app" "$zip"
printf '已生成 %s\n' "$app"
printf '已生成 %s\n' "$zip"
