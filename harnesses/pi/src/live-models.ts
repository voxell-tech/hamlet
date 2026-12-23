// Every provider's model list, read live from the provider rather than from the snapshot baked into pi when it was
// built. The snapshot stays as the fallback: a provider whose live list cannot be read keeps the models pi knew.
import type { Api, Model } from "@earendil-works/pi-ai";
import { createProvider, type Provider } from "@earendil-works/pi-ai/models";

/** One model a live list names, with what the list says of it beyond its id. */
export type Listed = {
    readonly id: string;
    readonly name?: string;
    readonly contextWindow?: number;
    readonly maxTokens?: number;
    readonly cost?: Partial<Model<Api>["cost"]>;
    readonly reasoning?: boolean;
    readonly input?: readonly ("text" | "image")[];
    /** False when the list itself says the model cannot be served, as an OpenRouter image model. */
    readonly chat?: boolean;
};

/** Reads a provider's live list at `root` with the bearer or API `key`. */
type Source = (
    root: string,
    key: string | undefined,
    signal: AbortSignal,
) => Promise<readonly Listed[]>;

/**
 * `provider` whose models, once refreshed, are what its own address lists live: the OpenAI compatible list at
 * `GET <baseUrl>/models` with the bearer key (Anthropic: `/v1/models` with `x-api-key` and `anthropic-version`;
 * Gemini: `x-goog-api-key`), and OpenRouter's `GET /models/user` with the key, else `GET /models`. A provider whose
 * read fails or names no model keeps its snapshot.
 */
export function withLiveModels(
    provider: Provider,
    source: Source = sourceOf(provider.id),
): Provider {
    const snapshot = provider.getModels();
    const known = new Map(snapshot.map((m) => [m.id, m]));
    return createProvider({
        id: provider.id,
        name: provider.name,
        ...(provider.baseUrl === undefined
            ? {}
            : { baseUrl: provider.baseUrl }),
        auth: provider.auth,
        models: snapshot,
        api: {
            stream: (model, input, options) =>
                provider.stream(model, input, options),
            streamSimple: (model, input, options) =>
                provider.streamSimple(model, input, options),
        },
        fetchModels: async ({ credential, signal, baseUrl }) => {
            if (signal.aborted) return [];
            const root = (baseUrl ?? provider.baseUrl ?? "").replace(
                /\/+$/,
                "",
            );
            const key =
                credential?.type === "oauth"
                    ? credential.access
                    : credential?.key;
            let listed: readonly Listed[];
            try {
                listed = await source(root, key, signal);
            } catch {
                // The snapshot stays.
                return [];
            }
            return listed.flatMap((entry) => {
                if (entry.chat === false) return [];
                const base =
                    known.get(entry.id) ??
                    familyOf(snapshot, entry.id) ??
                    (provider.id === "openrouter"
                        ? openRouterShape(entry, provider.id, root)
                        : undefined);
                if (base === undefined) return [];
                return [
                    {
                        ...shaped(base, entry),
                        id: entry.id,
                        provider: provider.id,
                    },
                ];
            });
        },
    });
}

/**
 * `entry` as OpenRouter serves a model its snapshot does not know: over OpenRouter's common API at `root`, with
 * OpenRouter's defaults for what the list leaves out.
 */
function openRouterShape(
    entry: Listed,
    provider: string,
    root: string,
): Model<Api> {
    return {
        id: entry.id,
        name: entry.name ?? entry.id,
        api: "openai-completions",
        provider,
        baseUrl: root,
        reasoning: entry.reasoning ?? false,
        input: entry.input === undefined ? ["text"] : [...entry.input],
        cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
        contextWindow: 32_768,
        maxTokens: 8192,
    };
}

/** `entry`'s fields over `base`, keeping `base`'s where the list gives none. */
function shaped(base: Model<Api>, entry: Listed): Model<Api> {
    const cost = entry.cost;
    const priced =
        cost?.input === undefined || cost.output === undefined
            ? base.cost
            : {
                  input: cost.input,
                  output: cost.output,
                  cacheRead: cost.cacheRead ?? cost.input,
                  cacheWrite: cost.cacheWrite ?? cost.input,
              };
    return {
        ...base,
        ...(entry.name === undefined ? {} : { name: entry.name }),
        contextWindow: entry.contextWindow ?? base.contextWindow,
        maxTokens: entry.maxTokens ?? base.maxTokens,
        cost: priced,
        ...(entry.reasoning === undefined
            ? {}
            : { reasoning: entry.reasoning }),
        ...(entry.input === undefined ? {} : { input: [...entry.input] }),
    };
}

/** How `id` lists its models live. */
function sourceOf(id: string): Source {
    return id === "openrouter" ? openRouter : listAt(id);
}

/** OpenRouter's `GET /models/user` with the key, else `GET /models` when the key is refused or absent. */
const openRouter: Source = async (root, key, signal) => {
    const get = (path: string, auth: boolean) =>
        fetch(`${root}${path}`, {
            signal,
            headers: {
                accept: "application/json",
                ...(auth && key !== undefined
                    ? { authorization: `Bearer ${key}` }
                    : {}),
            },
        });
    let response =
        key === undefined ? undefined : await get("/models/user", true);
    if (
        response === undefined ||
        response.status === 401 ||
        response.status === 403 ||
        response.status === 404
    )
        response = await get("/models", false);
    if (!response.ok || signal.aborted) return [];
    const body = record(await response.json());
    if (!Array.isArray(body.data)) return [];
    return body.data.flatMap((raw) => openRouterModel(record(raw)));
};

/** An OpenRouter entry as a listed model: chat models only, with its window, answer limit and price. */
function openRouterModel(value: Record<string, unknown>): Listed[] {
    const id = value.id;
    if (typeof id !== "string" || id === "") return [];
    const architecture = record(value.architecture);
    const outputs = architecture.output_modalities;
    if (Array.isArray(outputs) && !outputs.includes("text"))
        return [{ id, chat: false }];
    const top = record(value.top_provider);
    const pricing = record(value.pricing);
    const input = rate(pricing.prompt);
    const output = rate(pricing.completion);
    const window =
        positive(top.context_length) ?? positive(value.context_length);
    const answer = positive(top.max_completion_tokens);
    const modalities = architecture.input_modalities;
    return [
        {
            id,
            ...(typeof value.name === "string" ? { name: value.name } : {}),
            ...(window === undefined ? {} : { contextWindow: window }),
            ...(answer === undefined ? {} : { maxTokens: answer }),
            ...(input === undefined || output === undefined
                ? {}
                : {
                      cost: {
                          input,
                          output,
                          cacheRead: rate(pricing.input_cache_read) ?? input,
                          cacheWrite: rate(pricing.input_cache_write) ?? input,
                      },
                  }),
            ...(Array.isArray(value.supported_parameters)
                ? {
                      reasoning:
                          value.supported_parameters.includes("reasoning"),
                  }
                : {}),
            ...(Array.isArray(modalities)
                ? {
                      input: modalities.includes("image")
                          ? (["text", "image"] as const)
                          : (["text"] as const),
                  }
                : {}),
        },
    ];
}

/** `GET <root>/models` with `key`: the OpenAI-compatible list every other provider answers. */
function listAt(id: string): Source {
    return async (root, key, signal) => {
        const headers: Record<string, string> = {
            accept: "application/json",
        };
        if (id === "anthropic" && key !== undefined) {
            headers["x-api-key"] = key;
            headers["anthropic-version"] = "2023-06-01";
        } else if (id === "google" && key !== undefined) {
            headers["x-goog-api-key"] = key;
        } else if (key !== undefined) {
            headers.authorization = `Bearer ${key}`;
        }
        // Gemini pages at 50 unless asked for more.
        const url =
            id === "anthropic"
                ? `${root}/v1/models`
                : id === "google"
                  ? `${root}/models?pageSize=1000`
                  : `${root}/models`;
        const response = await fetch(url, { signal, headers });
        if (!response.ok) return [];
        const body = record(await response.json());
        const entries = body.data ?? body.models;
        if (!Array.isArray(entries)) return [];
        return entries.flatMap((entry) => {
            const value = record(entry);
            // Gemini names its models `models/<id>`, with no `id`.
            const valueId =
                id === "google" && typeof value.name === "string"
                    ? value.name.replace(/^models\//, "")
                    : value.id;
            if (typeof valueId !== "string" || valueId === "") return [];
            const name =
                id === "google"
                    ? value.displayName
                    : (value.display_name ?? value.name);
            return [
                {
                    id: valueId,
                    ...(typeof name === "string" && name !== ""
                        ? { name }
                        : {}),
                },
            ];
        });
    };
}

/**
 * The snapshot's newest model of the family `id` names: the same name without its trailing version numbers, such as
 * `claude-opus-5-6` belonging to the snapshot's `claude-opus-5-5` (or `deepseek-flash-9` to `deepseek-flash`).
 */
export function familyOf(
    snapshot: readonly Model<Api>[],
    id: string,
): Model<Api> | undefined {
    const family = id.replace(/(?:[-.]\d+)+$/, "");
    if (family === id) return undefined;
    const same = snapshot.filter(
        (m) => m.id === family || m.id.startsWith(`${family}-`),
    );
    return same.sort((a, b) =>
        b.id.localeCompare(a.id, undefined, { numeric: true }),
    )[0];
}

function record(value: unknown): Record<string, unknown> {
    return typeof value === "object" && value !== null && !Array.isArray(value)
        ? Object.fromEntries(Object.entries(value))
        : {};
}

function positive(value: unknown): number | undefined {
    return typeof value === "number" && value > 0 ? value : undefined;
}

/** A price in dollars per million tokens, from OpenRouter's dollars per token. */
function rate(value: unknown): number | undefined {
    if (typeof value !== "number" && typeof value !== "string")
        return undefined;
    const number = Number(value);
    return value === "" || !Number.isFinite(number) || number < 0
        ? undefined
        : number * 1_000_000;
}
