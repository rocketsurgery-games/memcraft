---
id: mem-e364
title: Touch controls overlap the hotbar in portrait
status: shaving
type: bug
priority: 2
created: '2026-12-25T15:42:23Z'
parent: mem-4431
tags:
- mobile
---

In portrait the hotbar (10 slots of 46 px, about 500 px) is wider than the phone and runs into the D-pad and side buttons. Scale the hotbar to the window width, and in portrait raise the controls above it.

#### 2026-12-25T15:42:24Z

*mobile-ui · kind: move · from: hairy · to: shaving · thread: ksQQWVBqr6aBSb6UN5q9vqR9EpLOALLdjJIBxBCA0aLJyrhJPreUvVwLftHG*

moved: hairy -> shaving

#### 2026-12-25T15:50:11Z

*mobile-ui · commit: d65a59f*

Fixed in `d65a59f` (pushed; see its commit message for the shape of the fix). Tests: 195 viewer tests pass, clippy clean. Waiting on Joel's try on a real phone before shearing.
