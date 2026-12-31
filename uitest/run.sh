#!/bin/sh
# Drives the UI in WebKit against a fake backend with made-up data.
set -eu
cd "$(dirname "$0")/.."
out=target/uitest
mkdir -p "$out"
cp -R ui/. "$out/"
cp uitest/mock.js "$out/"
sed -i '' 's#<script src="js/app.js" defer></script>#<script src="mock.js" defer></script><script src="js/app.js" defer></script>#' "$out/index.html"
swiftc -O uitest/web.swift -o "$out/web"
result=$("$out/web" "$out" "" -)
echo "$result"
echo "$result" | grep -q "PASS finished" && ! echo "$result" | grep -q FAIL
