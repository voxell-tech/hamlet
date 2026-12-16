#!/usr/bin/env python3
"""Survey a tree of Hamlet agents and flag what needs reorganizing.

Input is the JSON that the `read_agents` tool returns, saved to a file.
Prints the tree, a flag on each agent that needs work, and the pairs of
agents whose work looks alike (candidates for a merge).

Usage:
  python3 survey.py agents.json [--root agent#N] [--hamlet NAME]
"""

import argparse
import difflib
import json
import re
import sys

IMPORTED = re.compile(r"^Carry on the conversation brought in from ([^:]+):\s*(.*)$", re.S)
ADDRESS = re.compile(r"^(hand|agent#\d+)")
NAME_LIMIT = 24
STOP = set(
    "a an the and or of to in on for with is are was be it this that i u you we can "
    "do how what my me your our at as by from into then so if not please".split()
)
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I)
NOISE = re.compile(r"[0-9a-f]{8,}|[0-9a-f-]{20,}|\d+")


def parent_of(agent):
    parent = agent.get("parent") or ""
    match = ADDRESS.match(parent)
    return match.group(1) if match else None


def words(text):
    text = NOISE.sub(" ", text.lower())
    return [w for w in re.findall(r"[a-z][a-z_]+", text) if w not in STOP]


def topic(agent):
    """The text that says what an agent works on: its first prompt if imported."""
    purpose = (agent.get("purpose") or "").strip()
    match = IMPORTED.match(purpose)
    return match.group(2).strip() if match else purpose


def flags_for(agent, names_in_hamlet):
    name = (agent.get("name") or "").strip()
    purpose = (agent.get("purpose") or "").strip()
    flags = []
    imported = IMPORTED.match(purpose)
    if imported:
        flags.append("imported:" + imported.group(1).strip())
        flags.append("purpose=first-prompt")
        prompt = imported.group(2).strip()
        bare = re.sub(r"[^a-z0-9]", "", name.lower())
        if bare and re.sub(r"[^a-z0-9]", "", prompt.lower()).startswith(bare) and len(name) > 12:
            flags.append("name=from-prompt")
    elif not purpose:
        flags.append("no-purpose")
    elif re.search(r"\bsays:|^please\b|^continue\b", purpose, re.I):
        flags.append("purpose=a-message")
    if name and (
        re.search(r"[\[\]<>\"@?]|https?:|\(|\)$", name)
        or name.lower() in {"hi", "hello", "hey", "test", "untitled"}
        or (name[:1].islower() and " " in name)
    ):
        if "name=from-prompt" not in flags:
            flags.append("name=raw")
    if len(name) > NAME_LIMIT:
        flags.append("name>%d" % NAME_LIMIT)
    if names_in_hamlet.get(name.lower(), 0) > 1:
        flags.append("name=duplicate")
    return flags


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("file", help="read_agents JSON saved to a file, or - for stdin")
    parser.add_argument("--root", help="only this agent and those under it, e.g. agent#70")
    parser.add_argument("--hamlet", help="only agents of this hamlet (name, any case)")
    parser.add_argument("--similar", type=float, default=0.5, help="likeness for a merge pair, 0-1")
    args = parser.parse_args()

    raw = sys.stdin.read() if args.file == "-" else open(args.file, encoding="utf-8").read()
    try:
        data = json.loads(raw)
    except json.JSONDecodeError as err:
        sys.exit("error: %s is not the JSON read_agents returns: %s" % (args.file, err))
    agents = data.get("agents") if isinstance(data, dict) else data
    if not isinstance(agents, list):
        sys.exit("error: no `agents` list in %s" % args.file)

    by_address = {a["address"]: a for a in agents}
    children = {}
    for agent in agents:
        children.setdefault(parent_of(agent), []).append(agent["address"])

    if args.root:
        if args.root not in by_address:
            sys.exit("error: %s is not in the file" % args.root)
        keep, stack = set(), [args.root]
        while stack:
            address = stack.pop()
            keep.add(address)
            stack.extend(children.get(address, []))
        roots = [args.root]
    else:
        keep = set(by_address)
        roots = [a["address"] for a in agents if parent_of(a) not in by_address]
    if args.hamlet:
        keep = {k for k in keep if (by_address[k].get("hamlet") or "").lower() == args.hamlet.lower()}
        roots = [k for k in keep if parent_of(by_address[k]) not in keep]
    if not keep:
        sys.exit("error: no agents match")

    names = {}
    for address in keep:
        agent = by_address[address]
        key = (agent.get("hamlet"), (agent.get("name") or "").strip().lower())
        names[key] = names.get(key, 0) + 1

    counts = {}
    lines = []

    def walk(address, depth):
        agent = by_address[address]
        hamlet_names = {n: c for (h, n), c in names.items() if h == agent.get("hamlet")}
        flags = flags_for(agent, hamlet_names)
        for flag in flags:
            counts[flag.split(":")[0]] = counts.get(flag.split(":")[0], 0) + 1
        mark = " (lead)" if agent.get("lead") else ""
        about = re.sub(r"\s+", " ", topic(agent))[:70]
        lines.append("%s%s  %s%s%s" % ("  " * depth, address, agent.get("name") or "?", mark,
                                       "  [" + ", ".join(flags) + "]" if flags else ""))
        if about:
            lines.append("%s    - %s" % ("  " * depth, about))
        for child in sorted(children.get(address, []), key=lambda a: int(re.sub(r"\D", "", a) or 0)):
            if child in keep:
                walk(child, depth + 1)

    for root in roots:
        walk(root, 0)
    print("\n".join(lines))

    pairs = []
    pool = [a for a in keep if not by_address[a].get("lead") and a != "hand"]
    for i, first in enumerate(pool):
        for second in pool[i + 1:]:
            a, b = by_address[first], by_address[second]
            if a.get("hamlet") != b.get("hamlet"):
                continue
            wa, wb = words(topic(a) + " " + a.get("name", "")), words(topic(b) + " " + b.get("name", ""))
            shared = set(UUID.findall(a.get("purpose") or "")) & set(UUID.findall(b.get("purpose") or ""))
            if shared:
                pairs.append((1.01, first, second))
                continue
            if not wa or not wb:
                continue
            ratio = difflib.SequenceMatcher(None, wa, wb).ratio()
            jaccard = len(set(wa) & set(wb)) / len(set(wa) | set(wb))
            score = max(ratio, jaccard)
            if score >= args.similar:
                pairs.append((score, first, second))
    print("\nLook alike (check before merging; likeness 0-1, SAME THREAD = same imported thread id):")
    if pairs:
        for score, first, second in sorted(pairs, reverse=True)[:20]:
            label = "SAME THREAD" if score > 1 else "%.2f" % score
            print("  %s  %s %s  <->  %s %s" % (label, first, by_address[first].get("name"),
                                             second, by_address[second].get("name")))
    else:
        print("  none")
    summary = ", ".join("%s %d" % (k, v) for k, v in sorted(counts.items())) or "nothing flagged"
    print("\n%d agents. Flags: %s" % (len(keep), summary))


if __name__ == "__main__":
    main()
