# The Agent Bazaar

A pavilion in the world and a panel in the window where the chief brings
things home: models for the catalogue, skills for the library, whole
hamlets, and the outfits agents and hamlets wear
([`outfits.md`](outfits.md)). Agents and tools are listed too, as
samples.

## In the world

The Agent Bazaar is a striped pavilion and a ring of six stalls on ground
of its own near the terrace, in no hamlet. `bazaar/site.rs` finds dry
level ground clear of every hamlet and every other place. Each stall has
a stallholder, the pavilion a merchant, and shoppers stroll between them.
Lanterns, fairy lights and the glows over the avenue come on at dusk,
and a purchase is cheered: the merchant waves, embers rise and the
lights flare (`bazaar::Traded`). Small things are drawn and move only
while the camera is near, as the robots are.

The code is `hamlet_realm/src/bazaar.rs` and `bazaar/`: `pitch.rs`
stands it, `build/` makes its meshes, `stallholders.rs`, `merchant.rs`
and `shoppers.rs` its people, `lights.rs` and `bustle.rs` what glows and
moves. `stalls.rs` holds the stalls: `bazaar::Stall` names each (Models,
Agents, Tools, Skills, Hamlets, Outfits), and `Holder` says who keeps it;
the Outfits stall's is the costumier, Madame Perpetua, in
`build/stall/costumier.rs`. Its colours are the `awnings`, `fairy` and
`stalls` of `assets/palette.toml`, and its lights and people are tuned
under `[bazaar]` in `assets/world.toml`.

It answers the pointer as `Thing::Bazaar`, and each stall as
`Thing::Stall`. The chief's mascot goes to what is chosen and stands
where a visitor does (`chief::wickstep`). Its right-click menu opens the
panel, at the stall when one is clicked. Hamlet > Go to the Bazaar frames
it whole (`pick::frame_round`).

## The panel

`hamlet_app/src/screens/bazaar.rs` is the panel, a tab of the dock with
a tab of its own for each stall. It opens from the Hamlet menu (Open the
Agent Bazaar, Browse the Models, Browse the Hamlets), and from the
bazaar or a stall in the world.

Every stall is one shelf (`bazaar/shelf.rs`): its listings, searched by
words, put in order and narrowed, shown a page of rows at a time, and
one listing on a page of its own. `bazaar/view/parts.rs` is what the
shelves and pages are made of, out of the panels' own styles.

| Stall | What it shows | Where it comes from | What having one does |
|---|---|---|---|
| Models | OpenRouter's models, and those each other endpoint serves | `openrouter.ai/api/v1/models` | `edit` of the settings makes it the model of the lead, the agents or the workers, after a `read` of the models when the server has not listed it |
| Skills | skills.sh's most installed skills, and what a search finds | `skills.sh/api/...` | `take-skill` with its files |
| Hamlets | Hamlet templates | `bazaar/samples/hamlets.rs` | `found-from` with its lead and agents |
| Agents, Tools | What others made | `bazaar/samples/` | Nothing: the listings are samples |
| Outfits | The official skins, meshes and emotes agents and hamlets wear | The bazaar's server's catalogue of assets | Bought there; worn with an `outfit` edit, its file downloaded for the realm; see [`outfits.md`](outfits.md) |

OpenRouter's models run through the chief's sign-in with OpenRouter, or
an endpoint at its address. With neither, a model waits for one to be
set up and is chosen once there is.

The fetches run on the window's Tokio (`bazaar/fetch.rs`) and their
answers are taken in on the frame. With no runtime there is no fetch,
and the stall says it has nothing. `take-skill` and `found-from` are in
[`protocol.md`](protocol.md#the-agent-bazaar); a skill is taken in by
the server's `society/bazaar.rs`, which also founds a hamlet from a
template.

The panel's sizes are under `[bazaar]` in `assets/ui.toml`. The
`bazaar-*` scenes of `cargo run --example ui_gallery` draw each stall and
a page of each, with OpenRouter's and skills.sh's answers given by hand
(`bazaar::offer`).

## The bazaar's server

The app calls the bazaar's server over HTTP, using a typed client generated from
the server's OpenAPI specification. The server's address is the env `HAMLET_BAZAAR_URL`,
trimmed of trailing slashes, or `http://localhost:8787` by default; the app
re-reads it on each call, so it can be changed without restarting.

The app signs in by email and password, `POST /api/auth/sign-in/email`, and
keeps the token it returns, or reads from the `set-auth-token` header, in a
token file `bazaar-token` in the window's view folder, readable by its owner
alone, with the server it came from, who it signs in and the vault's data
key (`market/session.rs`). The app sends the token only to the server it
came from, shows itself signed in from the file before the server answers,
and signs out with `POST /api/auth/sign-out`. A token the server turns down
signs out.

## A Hamlet account

A Hamlet account is made, used and kept in the app, never in a browser
(`market/account.rs`, its sheets in `view/account.rs`). A sheet opens in
place of the stall's page; the stall's foot has Sign in, or Account and
Sign out beside who is signed in.

| Sheet | What it does | Route |
|---|---|---|
| Sign in | Takes the email and password. An email not yet verified turns to the code sheet, as the server sends a new code | `POST /api/auth/sign-in/email` |
| Make an account | Takes an email, a username (3 to 24 lowercase letters, digits, `-` or `_`) and a password of at least 10 characters, typed twice, then turns to the code sheet | `POST /api/auth/sign-up/email` |
| Verify your email | Takes the 6-digit code sent to the email, which runs out in 5 minutes; Send a new code asks for another. A verified account is signed in | `POST /api/auth/email-otp/verify-email`, `/send-verification-otp` |
| Forgot your password, Choose a new password | Sends a code to the email, then takes it with a new password. Choosing it ends the account's sign-ins elsewhere | `POST /api/auth/email-otp/request-password-reset`, `/reset-password` |
| Your account | Who is signed in, with Change username, Change password and Sign out, and the Seller part below | `GET /v1/me` |
| Choose a username | Asked after signing in to an account that has none; Change username opens it again | `POST /api/auth/update-user` |
| Change your password | Takes the password now and a new one; the server's new token is kept, and the vault's data key is locked again with the new password | `POST /api/auth/change-password` |
| Seller terms | The terms in force, to read and agree to | `GET /v1/seller-terms`, `POST /v1/me/seller-terms` |

A server that is not answering, as while it restarts, is asked again every
5 seconds for 2 minutes. A code the server did not take is said on the
sheet in words. These calls are written by hand over the same HTTP client
as the generated one, shaped by `openapi.json`
(`market/client.rs`, `Refusal::words` for the server's codes).

### Seller

A seller needs the seller terms agreed to and payouts set up on Stripe.
The desk form of a listing has a Seller part, and Your account the same:
Read the seller terms opens the sheet, and I agree sends the version read;
a version that changed while it was read is read again. Set up payouts
opens Stripe's page (`POST /v1/me/payouts`) once the terms are agreed
to, and Check payouts again asks Stripe whether the chief can be paid
(`GET /v1/me/payouts`). A listing with no price needs no payouts; a price
is at least $0.99. Putting a listing up for sale shows the seller terms
first where they are not agreed to.

### The OpenRouter key on every computer

An account's vault keeps the realm's OpenRouter key where the bazaar's
server cannot read it (`market/vault.rs`, `hamlet_protocol::vault`).

- At sign-in the window makes the password key (Argon2id) from the typed
  password and the vault's salt, and opens the data key with it
  (`GET /v1/me/vault`), or makes a vault of a new salt and data key
  (`PUT /v1/me/vault`) where there is none, or none that opens, as after a
  password reset. The data key is kept in `bazaar-token`; the password is
  not. Every value of the vault is `v1:` and base64.
- The window never sees the OpenRouter key. It hands the realm the data
  key: the realm seals its key for the vault (a `sealed` read), or opens
  the vault's into its credentials (an `unseal` login); see
  [`protocol.md`](protocol.md#the-openrouter-key-of-an-account).
- Sharing waits for the realm's providers. A vault's key goes to a realm
  without one, and a realm's to a vault without one
  (`PUT /v1/me/vault/openrouter`). A key connected later is sealed and
  kept as it comes.
- Removing OpenRouter's key in Settings forgets it in the realm
  (`forget` login) and in the vault (`DELETE /v1/me/vault/openrouter`).
  Signing out keeps the realm's key and forgets the data key.
- Connect OpenRouter first asks a spend limit, $10 unless changed, which
  OpenRouter's page is asked to fill in (`limit=<dollars>`).

## Buying and selling

The app can buy, sell, and install packages from the server. Buying a listing
opens a Stripe checkout on the server, then polls the purchase state every 5 seconds
up to 30 minutes, downloads the package once sold, and settles it into the realm
(`settle`). Selling packs an agent, hamlet or tools, uploads versions,
publishes them to list them, and unlists them. Installing runs the settled package
through the jobs `unpack` (for agents and hamlets) and `install-tools` (for tools).

The Outfits stall buys, owns and downloads official assets by the same
steps; see [`outfits.md`](outfits.md#buying-and-wearing-them).

The client code is `hamlet_app/src/screens/bazaar/market/client.rs` and
`market/lot.rs`, the domain types the UI uses; `market/assets.rs` calls the
assets' routes and `market/vault.rs` the vault's. The request builder is in
`crates/hamlet_bazaar_client`, generated from `crates/hamlet_bazaar_client/openapi.json`,
recorded from the server's commit in `openapi.commit`. Regenerate it with
`./crates/hamlet_bazaar_client/regenerate.sh`, and the client's facade checks
at build time that the protocol has been run once to initialize the generated schema.

The ignored test in `market/live.rs` drives the window's market against a
local bazaar server, end to end: two accounts, the vault, the seller terms,
an agent sold, published unverified, bought, downloaded and reported, and a
free and a paid official asset. Its doc comment says how to run it; without
`HAMLET_SERVER_DIR` it says so and passes.

### Checks

The bazaar's server runs **Checks** on a version of a listing. The version is
`Checking` while they run, `Verified` when they pass, and `Rejected` when one
says no, with a reason for each no, as `Agent 5 (Safety): ...`. A version
published before its checks, which then fail, is `Unverified` again with its
reasons kept. `GET /v1/me/listings` gives each listing of the chief's the
checks of its newest version (`market/lot.rs`, `Check`).

The desk form of a listing the chief sells starts with On the shelves
(`view/desk.rs`), which says where the listing stands and what the checks of
its newest version say:

- While they run, the version is said to be checked. Buyers keep the version
  before it until it passes. The window asks for what the chief sells every
  5 seconds while a version is checked, and for the shelves again once one
  has passed (`market/check.rs`).
- A version a check said no to shows its reasons, a line each, and Ask a
  human, which asks a person at the bazaar to look at it again
  (`POST /v1/listings/{id}/versions/{version}/human-review`). It is free,
  asked once, and not after the person decided; the form then says that the
  person is asked, and that they decided. The server emails what they decide.

The limits on selling are said with what to do about each (`Refusal::words`):
a verified email, an account 7 days old, 3 versions sent a day and 2 checked
at once. The `market-desk-rejected` scene of the gallery draws a rejected
version.

### Reporting a listing

The page of a listing someone else sells has a Report part for the one signed
in (`view/trade.rs`). Report opens a field for the reason, at most 1000
letters, and Send the report sends it (`POST /v1/listings/{id}/report`). A
listing is reported once by each chief; reporting it again is told as done
already.
