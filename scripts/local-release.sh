#!/usr/bin/env bash
# 本地编译并发布 GitHub Release（替代云端 release.yml，省 runner 编译时间）
# 用法：./scripts/local-release.sh v0.1.0 "标题" "说明"
set -euo pipefail
cd "$(dirname "$0")/.."

TAG="${1:?用法: local-release.sh <tag> [标题] [说明]}"
TITLE="${2:-弯心 APEX $TAG}"
NOTES="${3:-Bevy 0.20 + Avian3D 学科融合技能赛车原型}"

echo "==> cargo build --release"
cargo build --release

echo "==> 打包 linux 二进制 + 资产"
rm -rf dist && mkdir dist
cp target/release/apex dist/apex
cp -r assets dist/assets
(cd dist && tar czf "../apex-linux-x86_64-$TAG.tar.gz" .)
rm -rf dist

echo "==> git tag + push"
git tag -f "$TAG"
git push -f origin "$TAG"

echo "==> gh release create $TAG"
gh release create "$TAG" "apex-linux-x86_64-$TAG.tar.gz" \
  --title "$TITLE" --notes "$NOTES" \
  || gh release upload "$TAG" "apex-linux-x86_64-$TAG.tar.gz" --clobber

rm -f "apex-linux-x86_64-$TAG.tar.gz"
echo "==> 完成：https://github.com/Lurenjia-PasserbyA/apex---racing/releases/tag/$TAG"
