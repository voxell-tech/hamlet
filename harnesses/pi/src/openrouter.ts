// OpenRouter's live model list, over pi's built-in snapshot of it.
import type { Model } from "@earendil-works/pi-ai";
import { createProvider, type Provider } from "@earendil-works/pi-ai/models";

const BASE_URL = "https://openrouter.ai/api/v1";

/** `provider`, which lists the models its snapshot knows, listing every model OpenRouter lists for the key once refreshed. */
export function withLiveModels(provider: Provider): Provider {
    const snapshot = provider.getModels();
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
            const root = (baseUrl ?? provider.baseUrl ?? BASE_URL).replace(
                /\/+$/,
                "",
            );
            const key =
                credential?.type === "oauth"
                    ? credential.access
                    : credential?.key;
            const listed = await listing(root, key, signal);
            const known = new Map(
                snapshot
                    .filter(
                        (m): m is Model<"openai-completions"> =>
                            m.api === "openai-completions",
                    )
                    .map((m) => [m.id, m]),
            );
            return listed.flatMap((entry) => {
                const model = modelOf(provider.id, root, entry, known);
                return model === undefined ? [] : [model];
            });
        },
    });
}

/** The models the key may use, else every model OpenRouter lists when it has no key or is not told of one. */
async function listing(
    root: string,
    key: string | undefined,
    signal: AbortSignal,
): Promise<unknown[]> {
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
    if (!response.ok)
        throw new Error(
            `OpenRouter's model list failed: HTTP ${response.status}`,
        );
    const body: unknown = await response.json();
    const data = record(body).data;
    if (!Array.isArray(data))
        throw new Error("OpenRouter's model list was not a list");
    return data;
}

/** The chat model `entry` lists, like the snapshot's model of its id where there is one. */
function modelOf(
    provider: string,
    root: string,
    entry: unknown,
    known: ReadonlyMap<string, Model<"openai-completions">>,
): Model<"openai-completions"> | undefined {
    const value = record(entry);
    const id = value.id;
    if (typeof id !== "string" || id === "") return undefined;
    const architecture = record(value.architecture);
    const outputs = architecture.output_modalities;
    if (Array.isArray(outputs) && !outputs.includes("text")) return undefined;
    const top = record(value.top_provider);
    const window =
        positive(top.context_length) ?? positive(value.context_length);
    const answer = positive(top.max_completion_tokens);
    const pricing = record(value.pricing);
    const input = rate(pricing.prompt);
    const output = rate(pricing.completion);
    const before = known.get(id);
    const base: Model<"openai-completions"> = before ?? {
        id,
        name: typeof value.name === "string" ? value.name : id,
        api: "openai-completions",
        provider,
        baseUrl: root,
        reasoning:
            Array.isArray(value.supported_parameters) &&
            value.supported_parameters.includes("reasoning"),
        input:
            Array.isArray(architecture.input_modalities) &&
            architecture.input_modalities.includes("image")
                ? ["text", "image"]
                : ["text"],
        cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
        contextWindow: 32_768,
        maxTokens: 8192,
    };
    return {
        ...base,
        contextWindow: window ?? base.contextWindow,
        maxTokens: answer ?? Math.min(base.maxTokens, window ?? Infinity),
        cost:
            input === undefined || output === undefined
                ? base.cost
                : {
                      input,
                      output,
                      cacheRead: rate(pricing.input_cache_read) ?? input,
                      cacheWrite: rate(pricing.input_cache_write) ?? input,
                  },
    };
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
