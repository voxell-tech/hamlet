# The island, the terrace, and moving hamlets

The world is one island in open sea, its middle at the origin. The hamlets
stand on it. By its coast a **terrace** rises a storey over the plains,
holding the Hall, where the profiles live, the stage before the Hall, the
Library and the first Hearth. The Lighthouse, where the Hand works, stands
in a cove cut into the terrace's seaward side, the harbor's pier running
out from it.
The code is `hamlet_realm/src/generator/`, `hamlet_realm/src/terrace/` and
`hamlet_realm/src/harbor.rs`. The generator's type for what it draws a
hamlet as is `Town` (`society.found_town`).

`cargo run --release --example far_lands -- --out <dir>` draws the island
to stills. Settings are in `assets/world.toml`.

## Where things lie

The island grows about its middle and every town on it; nothing that stands
moves when it grows. Positions on the wire and in the record are world
positions.

The terrace lies `[land] terrace_out` from the middle, toward the sea on the
first of twelve bearings from the seed that no river runs near
(`LandData::lay_terrace`). A town keeps off it and off the side of the
island toward it (`LandData::by_terrace`), so the island never grows past
the terrace and it stays on the coast.

## The ground and the trees

The land is a function: `LandData::height(p)` gives the height at any point
from the seed and from what stands on the island. No part of it is stored.
The terrace is raised last (`Terrace::share`): level on its top, whose edge
wanders a little about its radius, and falling over `[land] terrace_slope`
to the ground about it. The cove is cut after it (`Cove::share`): a
round just wide enough for the Lighthouse and its walkway, opening by a
narrow inlet that widens out to sea, its walls wandering back a little.
`relief.wesl` raises the terrace and cuts the cove the same way.
The ground and the sea are drawn in patches (`hamlet_vfx::patch`), chosen
each frame.

Everything stands on the ground as it is drawn. `LandData::surface` is the
height of the finest patches' flat triangles. Roads, robots, houses and the
piers take their height from `surface`, never from the smooth `height`, so
none dips under a triangle. A coarser patch is drawn `tile_sink` under the
true ground, so a patch seen from far never covers what stands on the near
ground.

Trees are cut into tiles (`ground::wanted`). A tile's trees follow from the
seed, what stands on the island and the tile's own place, so they are the
same every time; tests hold it to that.

## A hamlet is its tree

A hamlet's lead lives in the hall on the common. The lead's agents that have
none under them live on `[generator.town] ring` houses round the common, and
each of its agents that has agents under it lives at the middle of a cluster
of its own, out between them (`generator/layout.rs`, `plot`). When those are
taken, more clusters open further out, behind the ring's houses
(`[generator.town] outer_out`). Clusters and the ring fill the far side from
the last, so a hamlet stays even all round. A cluster's middle faces the
common, and its houses gather in front of it, either side of the way in, so
the road in comes straight to the middle's door. When those are taken, the
cluster grows rows of two houses behind its middle, facing across the way
between them, as far as it needs. A middle has a small common of its own in front
of its door (`[generator.town] pad_radius`, `layout::pad`), paved as the
hamlet's common is and built with its house; the doors of its cluster face it,
and its roads run on to it. A house whose agent has agents under it flies a banner,
as the hall does.

The roads are the tree. An agent under another takes the first free house of
its parent's cluster, or the one nearest its parent deeper down
(`Society::add_child`), so nothing else moves, except that an agent on the
ring that comes to have agents under it moves to a free cluster's middle
first. Giving an agent a new parent moves it and those under it the same way
(`Society::reparent`), and a lead and the lead before it trade houses as
before. The road of a parent and its child is the only road inside a hamlet;
it shows the traffic of the child and everything under it
(`hamlet/roads.rs`). The roads between hamlets join their leads. A message
between two agents is walked by its sender along the roads: up the tree to
the common ancestor and down, through the leads when the two live in
different hamlets (`Society::way`, `Trips::send_way`).

A cluster whose rows have wet ground sends the newcomer to the free house
nearest its parent that is no cluster's middle. A hamlet has no last plot.

## A hamlet's claim grows with it

A hamlet builds within its radius (`Site::radius`): `[generator.town]
radius` while its houses stand on its first plots, and more by whole
`radius_step`s once a house stands further out (`Society::radius`). Its
claim is its radius and the room `keep_apart` keeps about it
(`LandData::claim`). The ground is levelled, trees are kept off and the
island reaches as far out as a hamlet has grown.

Every window lays the hamlets down the same way (`LandData::lay_out`): each
at its place, the cell `open_site` gave it or where a chief set it down, in
the order they were founded, those a chief set down first. One whose place
lies in a claim laid down before it is pushed out along one way, away from
that claim, until it is clear of every claim laid before it. Two hamlets at
their homes keep the distance the land gave them, and as much again as they
have grown. Nothing records a push: it follows from the tree, which comes
from the server. A push moves a hamlet as a chief's move does, so its houses,
roads and the harbor follow it.

## Always room for one more hamlet

`Society::found_town` never fails. `Land::open_site` walks a grid of cells
outward from the middle of the island and takes the first one that is dry,
clear of rivers, the terrace and every hamlet's claim. The island then grows
about the new hamlet; nothing that stood moves.

## The terrace and the harbor

Where each thing stands on the terrace is fixed in its frame
(`terrace.rs`), and none of it moves. A second chief's Hearth stands on a
ring about the terrace's foot (`chief::place::stand`). The Lighthouse
stands on its plinth at the head of the cove (`LandData::cove`), and the
pier runs out along the inlet from the plinth (`Harbor::of`). A timber
walkway winds up about the tower from the plinth to a platform a step over
the terrace (`terrace::Spiral`). The Hand's robot stands on the top
gallery, at work while the Hand is. Newcomers wait on the pier, and one let in
walks up the walkway, off the platform and into the Hall
(`terrace::to_hall`). The profile whose page the following
Hub shows (`terrace::Staged`) comes out of the Hall as a hologram and stands
on the stage.

What is drawn is bounded by the view and by `DetailSettings::town_far` and
`robots_far`, not by how many hamlets there are. The camera's focus is kept
within `CameraSettings::pan` of a place or the way between two
(`pick::Leash`), so a chief cannot slide into open sea.

## Moving a hamlet

A hamlet may stand (`Society::fits`) on the island's dry ground away from
rivers and the terrace, far enough from every other hamlet and claim, with
every house on a dry plot.

The hamlet keeps its site and the site moves (`Land::move_site`); everything
about the hamlet is keyed by its site and its agents.

The click in the world moves nothing itself. It sends `/move-hamlet <hamlet>
<x> <z>` and the world moves the hamlet when the server's state says so. A
place the ground cannot take is refused by the world.

## Other places

`Ground` names a place that holds a round of ground: a hamlet
(`Ground::Town`), a Hearth (`Ground::Chief`), the Library and the terrace.
Each has a claim on its ground (an entry of `society.claims`), which keeps
hamlets and new sites off it and lets the camera go to it. Only a hamlet is
picked up (`moving::pick_up`) and set down (`set_down` in
`hamlet_realm/src/orders.rs`).

A claim only keeps hamlets away. The ground itself is held by `Land::hold`,
which keeps a round level and clear of trees; the terrace keeps its own.
