---
id: mem-84ed
title: Phones keep stale viewer scripts after a reload; load errors are invisible
status: shaving
type: bug
priority: 2
created: '2026-12-25T15:42:21Z'
parent: mem-4431
tags:
- mobile
---

Reloading on a phone doesn't reliably fetch the new viewer: desktop needed a shift-reload, and phones have no equivalent. GitHub Pages serves every file with max-age=600 under fixed names (memcraft-viewer.js, memcraft-viewer_bg.wasm), and Netlify's proxy caches the same way, so a page can pair a new JS file with an old wasm and fail to load with nothing on screen. Fix: give the script and wasm per-build URLs, show load errors on the page with a reload that bypasses the cache, and show the build id in the menu.

#### 2026-12-25T15:42:23Z

*mobile-ui · kind: move · from: hairy · to: shaving · thread: ksQQWVBqr6aBSb6UN5q9vqR9EpLOALLdjJIBxBCA0aLJyrhJPreUvVwLftHG*

moved: hairy -> shaving

#### 2026-12-25T15:50:09Z

*mobile-ui · commit: d65a59f*

Fixed in `d65a59f` (pushed; see its commit message for the shape of the fix). Tests: 195 viewer tests pass, clippy clean. Waiting on Joel's try on a real phone before shearing.
