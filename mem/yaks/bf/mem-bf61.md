---
id: mem-bf61
title: Mouse and touch both act in desktop touch emulation (a held click breaks blocks twice over)
status: hairy
type: bug
priority: 2
created: '2026-12-25T15:42:22Z'
parent: mem-4431
tags:
- mobile
---

In Chrome's mobile emulation the browser grants the pointer lock, so a click acts through the mouse path (instant break) as well as through touch (hold to break). Once the screen has been touched (TouchMode), world clicks should come from touch only.
