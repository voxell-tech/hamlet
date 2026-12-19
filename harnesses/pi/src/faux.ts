import { access, readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import {
    calculateCost,
    createAssistantMessageEventStream,
    type ProviderStreams,
    type SimpleStreamOptions,
    type StreamFunction,
} from "@earendil-works/pi-ai";
import { createProvider, type Provider } from "@earendil-works/pi-ai/models";
import {
    createFauxCore,
    type FauxContentBlock,
    type FauxResponseFactory,
    fauxAssistantMessage,
    fauxText,
    fauxThinking,
    fauxToolCall,
} from "@earendil-works/pi-ai/providers/faux";
import { type Static, Type } from "typebox";
import { Compile } from "typebox/compile";
import { seen } from "./limits.ts";
import type { Limits } from "./protocol.ts";

type ToolArguments = Parameters<typeof fauxToolCall>[1];

/** A provider's limits as a script provides them: what a read answers, or what a turn learns. */
const ScriptLimits = Type.Object(
    {
        plan: Type.Optional(Type.String()),
        state: Type.Union([
            Type.Literal("ok"),
            Type.Literal("warning"),
            Type.Literal("refused"),
            Type.Literal("unknown"),
        ]),
        windows: Type.Array(
            Type.Object(
                {
                    id: Type.String({ minLength: 1 }),
                    name: Type.String({ minLength: 1 }),
                    length: Type.Optional(Type.Number()),
                    used: Type.Optional(
                        Type.Number({ minimum: 0, maximum: 100 }),
                    ),
                    resets: Type.Optional(Type.Number()),
                    money: Type.Optional(
                        Type.Object(
                            { cap: Type.Number(), left: Type.Number() },
                            { additionalProperties: false },
                        ),
                    ),
                },
                { additionalProperties: false },
            ),
        ),
    },
    { additionalProperties: false },
);

/** The provider and model a faux script answers as. */
export const FAUX = { provider: "faux", id: "faux-1" } as const;

const Step = Type.Union([
    Type.String(),
    Type.Object(
        {
            text: Type.Optional(Type.String()),
            thinking: Type.Optional(Type.String()),
            calls: Type.Optional(
                Type.Array(
                    Type.Object(
                        {
                            name: Type.String(),
                            arguments: Type.Record(
                                Type.String(),
                                Type.Unknown(),
                            ),
                        },
                        { additionalProperties: false },
                    ),
                ),
            ),
            /** The model's failure, answered in place of words and calls. */
            error: Type.Optional(Type.String()),
            /** Time the answer takes, which stopping the request does not cut short. */
            stallMs: Type.Optional(Type.Integer({ minimum: 0 })),
            /** A file the answer waits for, relative to the script's folder; stopping the request ends the wait. */
            holdUntil: Type.Optional(Type.String({ minLength: 1 })),
            /**
             * A JSON file of names and their words, relative to the script's folder, read when the answer is asked
             * for: each `{{name}}` in its calls' arguments becomes the words, for what is made only once the server
             * runs, such as a hamlet's id.
             */
            fill: Type.Optional(Type.String({ minLength: 1 })),
            /** What the turn learns of the faux provider's limits as it answers. */
            limits: Type.Optional(ScriptLimits),
        },
        { additionalProperties: false },
    ),
]);

const Steps = Type.Array(Step);

/**
 * Answers given in a model's place, one per request in order. A conversation of the agent with id `<id>` takes its
 * answers from `agents`, else one of a kind such as `errand` or `worker` from `kinds`, and either takes from `responses`
 * only when it has no list of its own. The format is the acceptance suite's.
 */
export const Script = Type.Object(
    {
        models: Type.Optional(Type.Array(Type.String({ minLength: 1 }))),
        responses: Type.Optional(Steps),
        agents: Type.Optional(
            Type.Record(Type.String({ pattern: "^[0-9]+$" }), Steps, {
                additionalProperties: false,
            }),
        ),
        kinds: Type.Optional(
            Type.Record(Type.String({ minLength: 1 }), Steps, {
                additionalProperties: false,
            }),
        ),
        /** Dollars per million tokens the faux model charges; the catalogue's price when absent. */
        price: Type.Optional(
            Type.Object(
                {
                    input: Type.Number({ minimum: 0 }),
                    output: Type.Number({ minimum: 0 }),
                },
                { additionalProperties: false },
            ),
        ),
        /** What a read of the faux provider's limits answers; it tells nothing of them when absent. */
        limits: Type.Optional(ScriptLimits),
        /** Tokens a second an answer streams at; at once when absent. */
        tokensPerSecond: Type.Optional(Type.Number({ exclusiveMinimum: 0 })),
    },
    { additionalProperties: false },
);
export type Script = Static<typeof Script>;

const scripts = Compile(Script);

/** The script in the JSON file `path`, with its held files resolved from the script's folder. */
export async function readScript(path: string): Promise<Script> {
    const value: unknown = JSON.parse(await readFile(path, "utf8"));
    if (!scripts.Check(value)) {
        const [error] = scripts.Errors(value);
        const at = error?.instancePath || "it";
        throw new Error(
            `${path} is not a faux script: ${at} ${error?.message ?? "is not valid"}`,
        );
    }
    const folder = dirname(resolve(path));
    const held = (steps: Static<typeof Steps>) =>
        steps.map((step) =>
            typeof step === "string"
                ? step
                : {
                      ...step,
                      ...(step.holdUntil === undefined
                          ? {}
                          : { holdUntil: resolve(folder, step.holdUntil) }),
                      ...(step.fill === undefined
                          ? {}
                          : { fill: resolve(folder, step.fill) }),
                  },
        );
    return {
        ...value,
        ...(value.responses === undefined
            ? {}
            : { responses: held(value.responses) }),
        ...(value.agents === undefined
            ? {}
            : {
                  agents: Object.fromEntries(
                      Object.entries(value.agents).map(([key, steps]) => [
                          key,
                          held(steps),
                      ]),
                  ),
              }),
        ...(value.kinds === undefined
            ? {}
            : {
                  kinds: Object.fromEntries(
                      Object.entries(value.kinds).map(([kind, steps]) => [
                          kind,
                          held(steps),
                      ]),
                  ),
              }),
    };
}

/** The list a conversation of `agent` and `kind` takes its answers from, or `""` for `responses`. */
export function queueOf(script: Script, agent: number, kind: string): string {
    if (script.agents?.[String(agent)] !== undefined) return `agent:${agent}`;
    if (script.kinds?.[kind] !== undefined) return `kind:${kind}`;
    return "";
}

/**
 * The faux provider answering with `script`. `caller` names the list a request takes from, as `queueOf` names it, by
 * the request's options. `guard` wraps the provider's streams.
 */
export function scriptedProvider(
    script: Script,
    caller: (options: SimpleStreamOptions | undefined) => string,
    guard: (streams: ProviderStreams) => ProviderStreams,
): Provider {
    const faux = createFauxCore({
        ...(script.tokensPerSecond === undefined
            ? {}
            : { tokensPerSecond: script.tokensPerSecond }),
        models: (script.models ?? [FAUX.id]).map((id) => ({
            id,
            ...(script.price === undefined
                ? {}
                : {
                      cost: { ...script.price, cacheRead: 0, cacheWrite: 0 },
                  }),
        })),
    });
    const shared = (script.responses ?? []).map(answer);
    const queues = new Map<string, FauxResponseFactory[]>([
        ...Object.entries(script.agents ?? {}).map(
            ([id, steps]): [string, FauxResponseFactory[]] => [
                `agent:${id}`,
                steps.map(answer),
            ],
        ),
        ...Object.entries(script.kinds ?? {}).map(
            ([kind, steps]): [string, FauxResponseFactory[]] => [
                `kind:${kind}`,
                steps.map(answer),
            ],
        ),
    ]);
    const exhausted: FauxResponseFactory = () =>
        fauxAssistantMessage("", {
            stopReason: "error",
            errorMessage: "No more faux responses queued",
        });
    // Set just before the core reads it, after the server's allowing, so a concurrent call cannot take another's step.
    const answered =
        (
            step: FauxResponseFactory,
        ): StreamFunction<string, SimpleStreamOptions> =>
        (model, context, options) => {
            faux.setResponses([step]);
            return faux.stream(model, context, options);
        };
    // A call takes its step as it is made, so concurrent calls take successive steps in the order they were made.
    // A call the server refuses reaches no model, so its step goes back for the next.
    const stream: StreamFunction<string, SimpleStreamOptions> = (
        model,
        context,
        options,
    ) => {
        // A caller with no list of its own, such as an agent the script names no steps for or a model check, takes from
        // `responses`.
        const queue = queues.get(caller(options)) ?? shared;
        const step = queue.shift();
        let made = false;
        const once = priced((model, context, options) => {
            made = true;
            return answered(step ?? exhausted)(model, context, options);
        });
        const out = guard({ stream: once, streamSimple: once }).stream(
            model,
            context,
            options,
        );
        void out.result().then(() => {
            if (!made && step !== undefined) queue.unshift(step);
        });
        return out;
    };
    const made = createProvider({
        id: faux.provider,
        auth: {
            apiKey: { name: "Faux", resolve: async () => ({ auth: {} }) },
        },
        models: faux.models,
        api: { stream, streamSimple: stream },
    });
    if (script.limits !== undefined) told.set(made, script.limits);
    return made;
}

/** The limits each faux provider's script provides to a read. */
const told = new WeakMap<Provider, Static<typeof ScriptLimits>>();

/** What a read of `provider`'s limits answers, when it is a faux provider whose script provides them. */
export function fauxLimits(provider: Provider): Limits | undefined {
    const limits = told.get(provider);
    return limits === undefined
        ? undefined
        : { checked: Date.now(), ...limits };
}

/** Prices each answer from its model's rates, as a real provider does. */
function priced(
    stream: StreamFunction<string, SimpleStreamOptions>,
): StreamFunction<string, SimpleStreamOptions> {
    return (model, context, options) => {
        const source = stream(model, context, options);
        const out = createAssistantMessageEventStream();
        void (async () => {
            for await (const event of source) {
                if (event.type === "done") {
                    event.message.usage.cost = calculateCost(
                        model,
                        event.message.usage,
                    );
                }
                out.push(event);
            }
            out.end(await source.result());
        })();
        return out;
    };
}

/** The answer of one step, made when it is asked for so it carries that time. */
function answer(step: Static<typeof Step>): FauxResponseFactory {
    if (typeof step === "string") return () => fauxAssistantMessage(step);
    const calls = step.calls ?? [];
    return async (_prompt, options) => {
        if (step.stallMs !== undefined) await sleep(step.stallMs);
        if (step.holdUntil !== undefined)
            await held(step.holdUntil, options?.signal);
        const words = step.fill === undefined ? {} : await names(step.fill);
        if (step.limits !== undefined)
            seen(FAUX.provider, { checked: Date.now(), ...step.limits });
        const content: FauxContentBlock[] = [
            ...(step.thinking === undefined
                ? []
                : [fauxThinking(step.thinking)]),
            ...(step.text === undefined ? [] : [fauxText(step.text)]),
            ...calls.map((call) =>
                // Parsed from JSON, so JSON throughout.
                fauxToolCall(
                    call.name,
                    filled(call.arguments, words) as ToolArguments,
                ),
            ),
        ];
        if (step.error !== undefined)
            return fauxAssistantMessage(content, {
                stopReason: "error",
                errorMessage: step.error,
            });
        return fauxAssistantMessage(content, {
            stopReason: calls.length > 0 ? "toolUse" : "stop",
        });
    };
}

/** The names and their words in the JSON file `file`. */
async function names(file: string): Promise<Record<string, string>> {
    const value: unknown = JSON.parse(await readFile(file, "utf8"));
    if (
        typeof value !== "object" ||
        value === null ||
        Object.values(value).some((v) => typeof v !== "string")
    )
        throw new Error(`${file} is not an object of words`);
    return value as Record<string, string>;
}

/** `value` with each `{{name}}` in its strings replaced by the words of `name`; a name with none stays. */
function filled(value: unknown, words: Record<string, string>): unknown {
    if (typeof value === "string")
        return value.replace(
            /\{\{([^{}]+)\}\}/g,
            (whole, name: string) => words[name] ?? whole,
        );
    if (Array.isArray(value)) return value.map((item) => filled(item, words));
    if (typeof value === "object" && value !== null)
        return Object.fromEntries(
            Object.entries(value).map(([key, item]) => [
                key,
                filled(item, words),
            ]),
        );
    return value;
}

/** Waits until `file` exists or `signal` aborts. */
async function held(file: string, signal: AbortSignal | undefined) {
    while (!signal?.aborted) {
        try {
            await access(file);
            return;
        } catch {
            await sleep(20);
        }
    }
}
