// Every provider's model list, read live from the provider rather than from the snapshot baked into pi when it was
// built. The snapshot stays as the fallback: a provider whose live list cannot be read keeps the models pi knew.
import type { Api, Model } from "@earendil-works/pi-ai";
import { createProvider, type Provider } from "@earendil-works/pi-ai/models";

/** A model a live list names: its id, and its name when the list gives one. */
export type Listed = { readonly id: string; readonly name?: string };

/**
 * `provider` whose models, once refreshed, are what its own address lists at `GET <baseUrl>/models`: the OpenAI
 * compatible list, with the bearer `key` when signed in to. Anthropic answers it at `/v1/models`, Gemini at
 * `/v1beta/models`, both with the same `data` (or `models`) field. A provider that cannot be read live, or whose
 * read fails or names no model, keeps its snapshot.
 */
export function withLiveModels(provider: Provider): Provider {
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
            if (root === "") return [];
            const key =
                credential?.type === "oauth"
                    ? credential.access
                    : credential?.key;
            const listed = await listing(provider.id, root, key, signal);
            if (listed.length === 0) return [];
            return listed.flatMap(({ id, name }) => {
                const shape = known.get(id) ?? familyOf(snapshot, id);
                if (shape === undefined) return [];
                return [
                    {
                        ...shape,
                        ...(name === undefined ? {} : { name }),
                        id,
                        provider: provider.id,
                    },
                ];
            });
        },
    });
}

/** The models `root/models` lists with `key`; a failed read gives none, and the snapshot stays. */
export async function listing(
    id: string,
    root: string,
    key: string | undefined,
    signal: AbortSignal,
): Promise<Listed[]> {
    const headers: Record<string, string> = { accept: "application/json" };
    if (id === "anthropic" && key !== undefined) {
        headers["x-api-key"] = key;
        headers["anthropic-version"] = "2023-06-01";
    } else if (id === "google" && key !== undefined) {
        headers["x-goog-api-key"] = key;
    } else if (key !== undefined) {
        headers.authorization = `Bearer ${key}`;
    }
    try {
        const url = id === "anthropic" ? `${root}/v1/models` : `${root}/models`;
        const response = await fetch(url, { signal, headers });
        if (!response.ok) return [];
        const body = record(await response.json());
        const entries = body.data ?? body.models;
        if (!Array.isArray(entries)) return [];
        return entries.flatMap((entry) => {
            const value = record(entry);
            const valueId = value.id;
            if (typeof valueId !== "string" || valueId === "") return [];
            const name = value.display_name ?? value.name;
            return [
                {
                    id: valueId,
                    ...(typeof name === "string" && name !== ""
                        ? { name }
                        : {}),
                },
            ];
        });
    } catch {
        return [];
    }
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
