import type { Credential } from "@earendil-works/pi-ai";
import { createModels } from "@earendil-works/pi-ai";
import { afterEach, expect, test, vi } from "vitest";
import { providers } from "../src/provider-set.ts";

afterEach(() => {
    vi.unstubAllGlobals();
});

function openrouter() {
    const provider = providers().find((p) => p.id === "openrouter");
    if (provider === undefined) throw new Error("no openrouter");
    return provider;
}

function listing(data: unknown[], seen: string[] = []) {
    vi.stubGlobal(
        "fetch",
        vi.fn(
            async (
                url: string,
                init?: { headers?: Record<string, string> },
            ) => {
                seen.push(
                    `${url} ${init?.headers?.authorization ?? ""}`.trim(),
                );
                return new Response(JSON.stringify({ data }), { status: 200 });
            },
        ),
    );
}

async function refreshed(
    key: string | undefined,
): Promise<{ id: string; contextWindow: number; cost: { input: number } }[]> {
    const provider = openrouter();
    const stored = new Map<string, Credential>();
    if (key !== undefined) stored.set("openrouter", { type: "api_key", key });
    const models = createModels({
        authContext: {
            env: async () => undefined,
            fileExists: async () => false,
        },
        credentials: {
            read: async (id: string) => stored.get(id),
            write: async () => {},
            delete: async () => {},
            modify: async (
                _id: string,
                update: (c?: Credential) => Credential | undefined,
            ) => update(undefined),
        } as never,
    });
    models.setProvider(provider);
    const done = await models.refresh({
        providers: ["openrouter"],
        force: true,
    });
    expect([...done.errors.values()]).toEqual([]);
    return models.getModels("openrouter") as never;
}

test("a dated variant OpenRouter lists is selectable and priced", async () => {
    const seen: string[] = [];
    listing(
        [
            {
                id: "deepseek/deepseek-v4.1-flash-1214",
                name: "DeepSeek V4.1 Flash (1214)",
                context_length: 128000,
                top_provider: { max_completion_tokens: 16000 },
                pricing: { prompt: "0.0000002", completion: "0.0000004" },
                architecture: {
                    input_modalities: ["text"],
                    output_modalities: ["text"],
                },
                supported_parameters: ["reasoning"],
            },
            {
                id: "some/image-maker",
                architecture: { output_modalities: ["image"] },
            },
        ],
        seen,
    );
    const list = await refreshed("sk-or-test");
    const added = list.find(
        (m) => m.id === "deepseek/deepseek-v4.1-flash-1214",
    );
    expect(added?.contextWindow).toBe(128000);
    expect(added?.cost.input).toBeCloseTo(0.2);
    expect(list.some((m) => m.id === "some/image-maker")).toBe(false);
    // The snapshot's models stay.
    expect(list.length).toBeGreaterThan(100);
    expect(seen[0]).toBe(
        "https://openrouter.ai/api/v1/models/user Bearer sk-or-test",
    );
});

test("a key OpenRouter refuses reads the public list", async () => {
    const fetched: string[] = [];
    vi.stubGlobal(
        "fetch",
        vi.fn(async (url: string) => {
            fetched.push(url);
            return url.endsWith("/models/user")
                ? new Response("no", { status: 403 })
                : new Response(JSON.stringify({ data: [{ id: "a/b-0101" }] }), {
                      status: 200,
                  });
        }),
    );
    const list = await refreshed("sk-or-test");
    expect(list.some((m) => m.id === "a/b-0101")).toBe(true);
    expect(fetched).toEqual([
        "https://openrouter.ai/api/v1/models/user",
        "https://openrouter.ai/api/v1/models",
    ]);
});

test("a model of the snapshot keeps its settings and takes the listed window", async () => {
    const first = openrouter().getModels()[0];
    if (first === undefined) throw new Error("no OpenRouter model");
    listing([{ id: first.id, context_length: 1234, pricing: {} }]);
    const list = await refreshed("sk-or-test");
    const same = list.filter((m) => m.id === first.id);
    expect(same).toHaveLength(1);
    const [found] = same;
    if (found === undefined) throw new Error("the model was lost");
    expect(found.contextWindow).toBe(1234);
});
