import type { Credential } from "@earendil-works/pi-ai";
import { createModels } from "@earendil-works/pi-ai";
import { afterEach, expect, test, vi } from "vitest";
import { providers } from "../src/provider-set.ts";

afterEach(() => {
    vi.unstubAllGlobals();
});

function provider(id: string) {
    const found = providers().find((p) => p.id === id);
    if (found === undefined) throw new Error(`no ${id}`);
    return found;
}

type Asked = { url: string; headers: Record<string, string> };

/** `id`'s provider refreshed by pi's models store, with `answer` as its `fetch`. */
async function refreshed(
    id: string,
    answer: (asked: Asked) => Response | Promise<Response>,
    credential?: Credential,
) {
    const asked: Asked[] = [];
    vi.stubGlobal(
        "fetch",
        vi.fn(
            async (
                url: string,
                init?: { headers?: Record<string, string> },
            ) => {
                const entry = { url, headers: init?.headers ?? {} };
                asked.push(entry);
                return answer(entry);
            },
        ),
    );
    const stored = new Map<string, Credential>();
    if (credential !== undefined) stored.set(id, credential);
    const models = createModels({
        authContext: {
            env: async () => undefined,
            fileExists: async () => false,
        },
        credentials: {
            read: async (key: string) => stored.get(key),
            write: async () => {},
            delete: async () => {},
            modify: async (
                _key: string,
                update: (c?: Credential) => Credential | undefined,
            ) => update(undefined),
        } as never,
    });
    models.setProvider(provider(id));
    const done = await models.refresh({ providers: [id], force: true });
    expect([...done.errors.values()]).toEqual([]);
    return { asked, models: models.getModels(id) };
}

test("Anthropic reads its live list with its own headers and lays it over the snapshot", async () => {
    const { asked, models } = await refreshed(
        "anthropic",
        () =>
            new Response(
                JSON.stringify({
                    data: [
                        {
                            id: "claude-opus-5-6",
                            display_name: "Claude Opus 5.6",
                        },
                        {
                            id: "claude-opus-5-5",
                            display_name: "Claude Opus 5.5",
                        },
                    ],
                }),
                { status: 200 },
            ),
        { type: "api_key", key: "sk-ant-test" },
    );
    expect(asked[0]?.url).toBe("https://api.anthropic.com/v1/models");
    expect(asked[0]?.headers["x-api-key"]).toBe("sk-ant-test");
    expect(asked[0]?.headers["anthropic-version"]).toBe("2023-06-01");
    const ids = models.map((m) => m.id);
    expect(ids).toContain("claude-opus-5-6");
    expect(ids).toContain("claude-opus-5-5");
    const newer = models.find((m) => m.id === "claude-opus-5-6");
    const older = models.find((m) => m.id === "claude-opus-5-5");
    expect(newer?.name).toBe("Claude Opus 5.6");
    expect(newer?.provider).toBe("anthropic");
    // A newer model of a known family takes the newest snapshot model's price and limits.
    expect(newer?.cost).toEqual(older?.cost);
    expect(newer?.contextWindow).toBe(older?.contextWindow);
});

test("OpenAI-compatible providers read their live list with the bearer key", async () => {
    const { asked, models } = await refreshed(
        "deepseek",
        () =>
            new Response(
                JSON.stringify({
                    data: [
                        { id: "deepseek-flash-9" },
                        { id: "deepseek-chat-9" },
                    ],
                }),
                { status: 200 },
            ),
        { type: "api_key", key: "sk-test" },
    );
    expect(asked[0]?.url).toBe("https://api.deepseek.com/models");
    expect(asked[0]?.headers.authorization).toBe("Bearer sk-test");
    // A newer model of a family the snapshot knows is listed; one of an
    // unknown family has no shape to take and is left out.
    expect(models.map((m) => m.id)).toContain("deepseek-flash-9");
    expect(models.map((m) => m.id)).not.toContain("deepseek-chat-9");
});

test("a provider whose live list fails keeps its snapshot", async () => {
    const { models } = await refreshed(
        "groq",
        () => new Response("not json", { status: 500 }),
        { type: "api_key", key: "gsk-test" },
    );
    expect(models.map((m) => m.id)).toEqual(
        provider("groq")
            .getModels()
            .map((m) => m.id),
    );
});

test("a provider signed out does not read a list", async () => {
    const { asked, models } = await refreshed("groq", () =>
        Response.json({ data: [{ id: "x" }] }),
    );
    expect(asked).toEqual([]);
    expect(models.map((m) => m.id)).toEqual(
        provider("groq")
            .getModels()
            .map((m) => m.id),
    );
});
