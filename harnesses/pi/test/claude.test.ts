import { randomUUID } from "node:crypto";
import {
    existsSync,
    mkdtempSync,
    readdirSync,
    readFileSync,
    rmSync,
    writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type {
    AssistantMessage,
    Credential,
    Message,
    Tool,
} from "@earendil-works/pi-ai";
import { createModels } from "@earendil-works/pi-ai";
import { normalizeContext } from "@earendil-works/pi-ai/utils/transcript";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { claudeProvider, programOf, signOut } from "../src/claude.ts";
import { limits } from "../src/claude-query.ts";
import { onSeen } from "../src/limits.ts";
import type { Limits } from "../src/protocol.ts";

const FAKE = join(import.meta.dirname, "fixtures", "claude.mjs");
const TOOLS: Tool[] = [
    {
        name: "read",
        description: "Read a file.",
        parameters: {
            type: "object",
            properties: { path: { type: "string" } },
        } as never,
    },
];

let home = "";
let log = "";

beforeEach(() => {
    home = mkdtempSync(join(tmpdir(), "hamlet-claude-"));
    log = join(home, "fake.jsonl");
    vi.stubEnv("HAMLET_CLAUDE_EXECUTABLE", FAKE);
    // The chief's own key, which the Claude program must not see.
    vi.stubEnv("ANTHROPIC_API_KEY", "chief-key");
});

afterEach(() => {
    vi.unstubAllEnvs();
    // A fake Claude process may still be writing as the test ends.
    rmSync(home, {
        recursive: true,
        force: true,
        maxRetries: 5,
        retryDelay: 100,
    });
});

/** The provider, on the fake Claude program running `runs`, one list of steps per process, and answering `usage`. */
function provider(runs: unknown[][], usage?: unknown, models?: unknown[]) {
    const script = join(home, "script.json");
    writeFileSync(script, JSON.stringify({ runs, log, usage, models }));
    vi.stubEnv("FAKE_CLAUDE_SCRIPT", script);
    const made = claudeProvider(home);
    if (made === undefined) throw new Error("no Claude program");
    const [model] = made.getModels();
    if (model === undefined) throw new Error("no Claude model");
    // The provider keeps sessions by pi's, which outlive a test.
    const sessionId = randomUUID();
    const call = (messages: Message[], systemPrompt = "Be brief.") =>
        made
            .streamSimple(
                model,
                normalizeContext({
                    systemPrompt,
                    messages,
                    tools: TOOLS,
                }),
                { sessionId, apiKey: "marker" },
            )
            .result();
    return { call, made };
}

function noted(): Record<string, unknown>[] {
    return readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line));
}

const user = (text: string): Message => ({
    role: "user",
    content: text,
    timestamp: 0,
});

const say = (message: Record<string, unknown>) => ({ say: message });

/** Claude's answer `text`, streamed as message events, then the end of the query's turn. */
const streamed = (text: string) => [
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: {
            type: "message_start",
            message: {
                id: "msg_2",
                usage: { input_tokens: 30, output_tokens: 1 },
            },
        },
    }),
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: {
            type: "content_block_start",
            index: 0,
            content_block: { type: "text", text: "" },
        },
    }),
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: {
            type: "content_block_delta",
            index: 0,
            delta: { type: "text_delta", text },
        },
    }),
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: { type: "content_block_stop", index: 0 },
    }),
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: {
            type: "message_delta",
            delta: { stop_reason: "end_turn" },
            usage: { output_tokens: 7 },
        },
    }),
    say({
        type: "stream_event",
        parent_tool_use_id: null,
        event: { type: "message_stop" },
    }),
    say({ type: "result", subtype: "success", is_error: false, result: text }),
];

/** Claude's answer `text`, delivered whole, then the end of the query's turn. */
const whole = (text: string) => [
    say({
        type: "assistant",
        parent_tool_use_id: null,
        message: {
            id: "msg_3",
            model: "claude-fake",
            content: [{ type: "text", text }],
            usage: { input_tokens: 40, output_tokens: 3 },
        },
    }),
    say({ type: "result", subtype: "success", is_error: false, result: text }),
];

test("a tool call waits in its query for pi's result, and the next input resumes the same Claude Code session", async () => {
    const { call } = provider([
        [
            say({
                type: "assistant",
                parent_tool_use_id: null,
                message: {
                    id: "msg_1",
                    model: "claude-fake",
                    content: [
                        {
                            type: "tool_use",
                            id: "toolu_1",
                            name: "mcp__hamlet__read",
                            input: { path: "a" },
                        },
                    ],
                    usage: { input_tokens: 20, output_tokens: 5 },
                },
            }),
            { call: { id: "toolu_1", name: "read", arguments: { path: "a" } } },
            ...streamed("It says hi."),
        ],
        whole("You're welcome."),
    ]);
    const asked = user("Read a");
    const firstAnswer = await call([asked]);
    // The server's scrub round trip sorts object keys before pi keeps the answer.
    const calls = {
        ...firstAnswer,
        content: [
            {
                arguments: { path: "a" },
                id: "toolu_1",
                name: "read",
                type: "toolCall",
            },
        ],
    } satisfies AssistantMessage;
    expect(calls.stopReason).toBe("toolUse");
    expect(firstAnswer.content).toEqual([
        {
            type: "toolCall",
            id: "toolu_1",
            name: "read",
            arguments: { path: "a" },
        },
    ]);

    const result: Message = {
        role: "toolResult",
        toolCallId: "toolu_1",
        toolName: "read",
        content: [{ type: "text", text: "hi" }],
        isError: false,
        timestamp: 0,
    };
    const answered = await call([asked, calls, result]);
    expect(answered.stopReason).toBe("stop");
    expect(text(answered)).toBe("It says hi.");
    expect(answered.usage).toMatchObject({ input: 30, output: 7 });
    // One process answered both calls, the result reaching the call that waited for it.
    expect(noted()).toMatchObject([
        { run: 0, prompt: [{ type: "text", text: "Read a" }] },
        { run: 0, result: { content: [{ type: "text", text: "hi" }] } },
    ]);

    const kept = {
        ...answered,
        content: [{ text: "It says hi.", type: "text" }],
    } satisfies AssistantMessage;
    const thanks = await call([asked, calls, result, kept, user("Thanks")]);
    expect(text(thanks)).toBe("You're welcome.");
    // The next input resumes the first query's own session, given only what is new.
    const first = String(noted()[0]?.session);
    const resumed = noted()[2];
    expect(resumed).toMatchObject({
        run: 1,
        prompt: [{ type: "text", text: "Thanks" }],
        resume: first,
        config: join(home, "claude"),
        apiKey: null,
    });
    const records = String(resumed?.resumed);
    for (const seen of [
        "Read a",
        '"name":"mcp__hamlet__read"',
        '"tool_use_id":"toolu_1"',
        "It says hi.",
    ])
        expect(records).toContain(seen);
    // That session is kept for the input after, and no other is left.
    await vi.waitFor(() => expect(sessions()).toEqual([`${first}.jsonl`]));
});

test("an input after a change to the history before it starts from pi's history in a new session", async () => {
    const { call } = provider([whole("Hi."), whole("Again, hi.")]);
    const hello = await call([user("Hello")]);
    expect(text(hello)).toBe("Hi.");
    const first = String(noted()[0]?.session);

    // pi summarised or edited what came before, so the first session no longer holds it.
    const again = await call([user("Hello, edited"), hello, user("Again")]);
    expect(text(again)).toBe("Again, hi.");
    const second = noted()[1];
    expect(second).toMatchObject({
        run: 1,
        prompt: [{ type: "text", text: "Again" }],
    });
    expect(second?.resume).not.toBe(first);
    expect(String(second?.resumed)).toContain("Hello, edited");
    // The first session is removed, and the new one kept.
    await vi.waitFor(() =>
        expect(sessions()).toEqual([`${String(second?.session)}.jsonl`]),
    );
});

test("changed instructions use a new Claude session", async () => {
    const { call } = provider([whole("Hi."), whole("Again, hi.")]);
    const asked = user("Hello");
    const hello = await call([asked]);
    const first = noted()[0]?.session;
    await call([asked, hello, user("Again")], "Answer in French.");
    const second = noted()[1];
    expect(second?.resume).not.toBe(first);
    expect(String(second?.resumed)).toContain("Hello");
    await vi.waitFor(() =>
        expect(sessions()).toEqual([`${String(second?.session)}.jsonl`]),
    );
});

test("a turn Claude bills beyond the plan fails", async () => {
    const { call } = provider([
        [
            say({
                type: "rate_limit_event",
                rate_limit_info: { status: "rejected", isUsingOverage: true },
            }),
            ...whole("Billed."),
        ],
    ]);
    const answer = await call([user("Hello")]);
    expect(answer.stopReason).toBe("error");
    expect(answer.errorMessage).toMatch(/beyond your plan/);
});

test("a turn tells what Claude says of the plan's limits as it runs", async () => {
    const told: [string, Limits][] = [];
    const stop = onSeen((provider, limits) => told.push([provider, limits]));
    const { call } = provider([
        [
            say({
                type: "rate_limit_event",
                rate_limit_info: {
                    status: "allowed_warning",
                    rateLimitType: "five_hour",
                    utilization: 0.91,
                    resetsAt: 1_900_000_000,
                },
            }),
            ...whole("Close."),
        ],
    ]);
    try {
        await call([user("Hello")]);
    } finally {
        stop();
    }
    expect(told).toEqual([
        [
            "claude",
            {
                checked: expect.any(Number),
                state: "warning",
                windows: [
                    {
                        id: "five_hour",
                        name: "Session",
                        length: 300,
                        used: 91,
                        resets: 1_900_000_000_000,
                    },
                ],
            },
        ],
    ]);
});

test("the plan's limits are asked of the Claude program, without a turn", async () => {
    const { made } = provider([], {
        subscription_type: "max",
        rate_limits_available: true,
        rate_limits: {
            five_hour: { utilization: 46, resets_at: "2100-01-01T16:40:00Z" },
            seven_day: { utilization: 34, resets_at: "2100-01-05T09:10:00Z" },
            model_scoped: [
                {
                    display_name: "Fable",
                    utilization: 0,
                    resets_at: "2100-01-05T09:10:00Z",
                },
            ],
        },
        behaviors: null,
    });
    const program = programOf(made);
    if (program === undefined) throw new Error("no Claude program");
    const read = await limits(program, AbortSignal.timeout(10_000));
    expect(read).toEqual({
        checked: expect.any(Number),
        plan: "Max",
        state: "ok",
        windows: [
            {
                id: "five_hour",
                name: "Session",
                length: 300,
                used: 46,
                resets: Date.parse("2100-01-01T16:40:00Z"),
            },
            {
                id: "seven_day",
                name: "Weekly",
                length: 10_080,
                used: 34,
                resets: Date.parse("2100-01-05T09:10:00Z"),
            },
            {
                id: "model:Fable",
                name: "Weekly · Fable",
                length: 10_080,
                used: 0,
                resets: Date.parse("2100-01-05T09:10:00Z"),
            },
        ],
    });
    // No turn ran, so no prompt reached the program.
    expect(existsSync(log)).toBe(false);
});

test("the models Claude's program offers are listed over the snapshot, newer ones like their family", async () => {
    const { made } = provider([], undefined, [
        {
            value: "default",
            displayName: "Default (recommended)",
            description: "Default model",
        },
        {
            value: "sonnet",
            displayName: "Sonnet",
            description: "Everyday tasks",
        },
        {
            value: "claude-opus-5-6",
            displayName: "Opus 5.6",
            description: "Most capable",
            supportsEffort: true,
            supportedEffortLevels: ["low", "medium", "high", "xhigh", "max"],
        },
        { value: "claude-opus-5-5", displayName: "Opus 5.5" },
        { value: "claude-opus-5-7", displayName: "Opus 5.7" },
    ]);
    const before = made.getModels().map((m) => m.id);
    // The snapshot carries the releases of the day pi-ai was built; the program's list may name a newer one.
    await refreshed(made);
    const models = made.getModels();
    // The snapshot stays, with the program's own list laid over it.
    expect(models.map((m) => m.id)).toContain("claude-opus-5-6");
    expect(models.map((m) => m.id)).toContain("claude-opus-5-5");
    for (const id of before)
        if (id !== "claude-opus-5-5")
            expect(models.map((m) => m.id)).toContain(id);
    // The program's aliases are left out.
    const ids = models.map((m) => m.id);
    expect(ids).not.toContain("default");
    expect(ids).not.toContain("sonnet");
    const listed = models.find((m) => m.id === "claude-opus-5-6");
    const older = models.find((m) => m.id === "claude-opus-5-5");
    const family = models.find((m) => m.id === "claude-opus-5-7");
    expect(listed?.name).toBe("Opus 5.6");
    expect(listed?.provider).toBe("claude");
    // The snapshot's own 5.6 keeps its shape, and its name too, since the snapshot knows it.
    expect(listed?.cost).toEqual(snapshotOpus("claude-opus-5-6")?.cost);
    // A model the snapshot knows keeps its own cost and limits.
    expect(older).toEqual({
        ...snapshotOpus("claude-opus-5-5"),
        provider: "claude",
        name: "Opus 5.5",
    });
    // A newer one of a known family is priced and sized like the family's newest snapshot model.
    expect(family?.cost).toEqual(listed?.cost);
    expect(family?.contextWindow).toBe(listed?.contextWindow);
    expect(family?.maxTokens).toBe(listed?.maxTokens);
});

test("a program that lists aliases resolves each to its wire model", async () => {
    const { made } = provider([], undefined, [
        {
            value: "default",
            resolvedModel: "claude-opus-5-6",
            displayName: "Default (recommended)",
            description: "Default model",
        },
        {
            value: "opus",
            resolvedModel: "claude-opus-5-6",
            displayName: "Opus",
            description: "Most capable",
        },
        {
            value: "sonnet",
            resolvedModel: "claude-sonnet-5-6",
            displayName: "Sonnet",
            description: "Everyday tasks",
        },
    ]);
    await refreshed(made);
    const ids = made.getModels().map((m) => m.id);
    expect(ids).toContain("claude-opus-5-6");
    expect(ids).toContain("claude-sonnet-5-6");
    expect(ids).not.toContain("opus");
    expect(ids).not.toContain("sonnet");
    expect(ids).not.toContain("default");
    const opus = made.getModels().find((m) => m.id === "claude-opus-5-6");
    expect(opus?.provider).toBe("claude");
});

test("a resolved model the snapshot does not know takes its wire ID, not the first alias's name", async () => {
    const { made } = provider([], undefined, [
        {
            value: "default",
            resolvedModel: "claude-opus-5-7",
            displayName: "Default (recommended)",
            description: "Default model",
        },
        {
            value: "opus",
            resolvedModel: "claude-opus-5-7",
            displayName: "Opus",
            description: "Most capable",
        },
    ]);
    await refreshed(made);
    const opus = made.getModels().find((m) => m.id === "claude-opus-5-7");
    expect(opus?.name).toBe("claude-opus-5-7");
});

test("a program that offers no models keeps the snapshot", async () => {
    const { made } = provider([]);
    const before = made.getModels().map((m) => m.id);
    await refreshed(made);
    expect(made.getModels().map((m) => m.id)).toEqual(before);
    expect(before).toContain("claude-opus-5-5");
});

function snapshotOpus(id: string) {
    const { made } = provider([]);
    const model = made.getModels().find((m) => m.id === id);
    if (model === undefined) throw new Error(`no ${id} in the snapshot`);
    return model;
}

/** Refreshes `made`'s models the way the server asks a runtime to. */
async function refreshed(made: NonNullable<ReturnType<typeof claudeProvider>>) {
    const models = createModels({
        authContext: {
            env: async () => undefined,
            fileExists: async () => false,
        },
        credentials: {
            read: async (id: string) =>
                id === "claude"
                    ? {
                          type: "oauth" as const,
                          access: "marker",
                          refresh: "marker",
                          expires: Number.MAX_SAFE_INTEGER,
                      }
                    : undefined,
            write: async () => {},
            delete: async () => {},
            modify: async (
                _id: string,
                update: (c?: Credential) => Credential | undefined,
            ) => update(undefined),
        } as never,
    });
    models.setProvider(made);
    await models.refresh({ providers: ["claude"], force: true });
}

test("signing out runs the Claude program's own sign-out in its folder", async () => {
    const { made } = provider([]);
    const program = programOf(made);
    if (program === undefined) throw new Error("no Claude program");
    await signOut(program, AbortSignal.timeout(10_000));
    expect(noted()).toEqual([{ logout: join(home, "claude") }]);
});

test("a tool wait can resume its saved Claude transcript after the runtime restarts", async () => {
    const { call } = provider([
        [
            say({
                type: "assistant",
                message: {
                    id: "msg_waiting",
                    model: "claude-fake",
                    content: [
                        {
                            type: "tool_use",
                            id: "toolu_waiting",
                            name: "mcp__hamlet__read",
                            input: { path: "a" },
                        },
                    ],
                    usage: { input_tokens: 20, output_tokens: 5 },
                },
            }),
            {
                call: {
                    id: "toolu_waiting",
                    name: "read",
                    arguments: { path: "a" },
                },
            },
        ],
        whole("I read it."),
        whole("You're welcome."),
    ]);
    // Shorten only the parking timer so the fake process closes before reloading the runtime.
    const original = globalThis.setTimeout;
    let expired!: () => void;
    const timedOut = new Promise<void>((resolve) => {
        expired = resolve;
    });
    const timer = vi
        .spyOn(globalThis, "setTimeout")
        .mockImplementation((fn, delay, ...args) =>
            delay === 300_000
                ? original(() => {
                      fn(...args);
                      expired();
                  }, 20)
                : original(fn, delay, ...args),
        );
    const asked = user("Read a");
    const calls = await call([asked]).finally(() => timer.mockRestore());
    expect(calls.stopReason).toBe("toolUse");
    await timedOut;
    const first = noted()[0]?.session;

    vi.resetModules();
    const result: Message = {
        role: "toolResult",
        toolCallId: "toolu_waiting",
        toolName: "read",
        content: [{ type: "text", text: "" }],
        isError: false,
        timestamp: 0,
    };
    const answered = await call([asked, calls, result]);
    expect(text(answered)).toBe("I read it.");
    const resumed = noted()[1];
    expect(resumed?.resume).toBe(first);
    expect(String(resumed?.resumed)).toContain("(read gave no output)");
    expect(
        String(resumed?.resumed).match(/"tool_use_id":"toolu_waiting"/g),
    ).toHaveLength(1);

    vi.resetModules();
    const thanks = await call([asked, calls, result, answered, user("Thanks")]);
    expect(text(thanks)).toBe("You're welcome.");
    expect(noted()[2]).toMatchObject({
        resume: first,
        prompt: [{ type: "text", text: "Thanks" }],
    });
});

function text(message: AssistantMessage): string {
    return message.content
        .flatMap((block) => (block.type === "text" ? [block.text] : []))
        .join("");
}

function sessions(): string[] {
    const projects = join(home, "claude", "projects");
    return existsSync(projects)
        ? readdirSync(projects).flatMap((project) =>
              readdirSync(join(projects, project)),
          )
        : [];
}
