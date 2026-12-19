---
id: mem-1a09
title: 'Multiplayer hosted instance: share links, auth, live play'
status: hairy
type: feature
priority: 3
created: '2026-12-19T19:20:21Z'
tags:
- multiplayer
---

A long-lived hosted instance of one world that Joel and Mem can both be in at once. You reach it through an unguessable share link, and later through sign-in, so nobody else can get in or change things.

Builds on the world server (mem-a1f7, `crates/memcraft-server`): one world dir, no auth, saves by edited column, last save of a column wins, and no live view of other players' edits.

## Share links (settled for now)

The printed treehouse's QR code carries one, so its format is permanent. See the `Decision:` note.

- Form: `https://j15r.com/memcraft/#s=<token>`
- Token: 128 bits from the OS CSPRNG, base64url without padding (22 characters), made by [scripts/share_url.sh](../scripts/share_url.sh). It's kept in the git-ignored `share-token.txt` and must never be committed, because this repo and this farm are public.
- A token names an instance and doesn't grant anything by itself. The server maps token → instance, so the world behind it can change or move. If the token ever leaks, the server can stop honouring it, but the print can't be changed.

## Open questions

- [ ] What does `j15r.com/memcraft` serve? Right now it's a 404 (a Hugo site behind Cloudflare). It needs a page that reads `location.hash` and opens the instance, or explains when there's none.
- [ ] Hosting: where the server runs (always on), and how the page at j15r.com reaches it (same origin under a path, or CORS to a subdomain).
- [ ] Auth: who can do what. The likely start is a share link for viewing and sign-in for editing. Options: passkeys, magic email link, GitHub OAuth, or Cloudflare Access in front of the server.
- [ ] Live multiplayer: other players' positions and block edits pushed over WebSocket, and how edits to the same column conflict, beyond today's last-save-wins.
- [ ] Characters: show each player as their figure (Steve, Mem). The skins are already in `assets/skins`.
