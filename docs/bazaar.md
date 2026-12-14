# The Agent Bazaar

A pavilion in the world and a panel in the window where the chief brings
things home: models for the catalogue, skills for the library and whole
hamlets. Agents and tools are listed too, as samples.

## In the world

The Agent Bazaar is a striped pavilion and a ring of stalls on ground of
its own near the terrace, in no hamlet. `bazaar/site.rs` finds dry level
ground clear of every hamlet and every other place. Each stall has a
stallholder, the pavilion a merchant, and shoppers stroll between them.
Lanterns, fairy lights and the glows over the avenue come on at dusk,
and a purchase is cheered: the merchant waves, embers rise and the
lights flare (`bazaar::Traded`). Small things are drawn and move only
while the camera is near, as the robots are.

The code is `hamlet_realm/src/bazaar.rs` and `bazaar/`: `pitch.rs`
stands it, `build/` makes its meshes, `stallholders.rs`, `merchant.rs`
and `shoppers.rs` its people, `lights.rs` and `bustle.rs` what glows and
moves. `stalls.rs` holds the stalls: `bazaar::Stall` names each (Models,
Agents, Tools, Skills, Hamlets), and `Holder` says who keeps it. Its
colours are the `awnings`, `fairy` and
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
token file `bazaar-token` beside the realm's credentials. The app sends the
token only to the server it came from and signs out with `POST /api/auth/sign-out`.

A session ends when the chief closes the app. Email verification, password reset,
account rename, payouts and seller terms are not in this branch; sign-up is
only once per address.

The app can buy, sell, and install packages from the server. Buying a listing
opens a Stripe checkout on the server, then polls the purchase state every 5 seconds
up to 30 minutes, downloads the package once sold, and settles it into the realm
(`settle`). Selling packs an agent, hamlet or tools, uploads versions,
publishes them to list them, and unlists them. Installing runs the settled package
through the jobs `unpack` (for agents and hamlets) and `install-tools` (for tools).

The client code is `hamlet_app/src/screens/bazaar/market/client.rs` and
`market/lot.rs`, the domain types the UI uses. The request builder is in
`crates/hamlet_bazaar_client`, generated from `crates/hamlet_bazaar_client/openapi.json`,
recorded from the server's commit in `openapi.commit`. Regenerate it with
`./crates/hamlet_bazaar_client/regenerate.sh`, and the client's facade checks
at build time that the protocol has been run once to initialize the generated schema.
