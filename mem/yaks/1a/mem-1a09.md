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

#### 2026-12-19T19:20:21Z

*print-export*

Decision: share links are `https://j15r.com/memcraft/#s=<token>`, with a 128-bit base64url token (22 characters).

- **Fragment, not a path** (`/memcraft/share/<token>`, which Joel suggested): the token never reaches the web server, Cloudflare's logs or `Referer` headers, and one static page can serve every link without rewrite rules. The viewer is a client-side app anyway, so its script reads `location.hash` and passes the token to the server's API.
- **Short enough for a small QR code:** 51 bytes fits version 3 (29 x 29) at ECC L. `/share/<token>` is 54 bytes, which needs version 4 (33 x 33), making modules smaller on the same base.
- **128 bits:** too many to guess, even without rate limiting. base64url is mixed case, so it uses byte mode. An uppercase base32 token in alphanumeric mode would pack tighter, but it isn't needed at this length.
- **`s=` key:** leaves room for other fragment fields later.

The token can't be changed once printed, so the server must treat it as an instance id it can remap or revoke, never as a credential that grants editing.
