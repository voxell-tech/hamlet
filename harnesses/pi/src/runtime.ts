import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync } from "node:fs";
import { dirname } from "node:path";
import type { Context } from "@earendil-works/chord/context";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import type { AssistantMessage } from "@earendil-works/pi-ai";
import {
    createModels,
    type MutableModels,
    type Provider,
} from "@earendil-works/pi-ai/models";
import { CodemodeSandbox } from "@earendil-works/pi-codemode";
import {
    type Conversation,
    type ConversationId,
    type Cursor,
    configure,
    createRegistry,
    defineDoc,
    type EntryId,
    Harness,
    type HarnessSettings,
    InboxDoc,
    type InboxState,
    LiveDoc,
    type LiveState,
    ProviderDoc,
    type Registry,
    type SubmissionId,
    type TaskId,
} from "@earendil-works/pi-durable";
import { createCodemodeExtension } from "@earendil-works/pi-durable/codemode";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import {
    type Channel,
    type Outgoing,
    type ServerReply,
    type ServerRequest,
    unexpected,
} from "./channel.ts";
import { contextTokens } from "./context.ts";
import { serverCredentials } from "./credentials.ts";
import { entriesOf } from "./earlier.ts";
import { hamletExtension, Waits } from "./extension.ts";
import { fault } from "./faults.ts";
import { FAUX, queueOf, readScript, scriptedProvider } from "./faux.ts";
import { blocksOf, itemOf } from "./items.ts";
import { onSeen } from "./limits.ts";
import {
    ANSWER_SHARE,
    allowedStreams,
    DEFAULT_WINDOW,
    type Gate,
    modelProvider,
} from "./models.ts";
import {
    type Capability,
    type ConversationKind,
    type Mark,
    type ModelRef,
    type Partial,
    PROTOCOL_VERSION,
    type ToolSpec,
    type Usage,
} from "./protocol.ts";
import { providers } from "./provider-set.ts";
import { providerWork } from "./providers.ts";
import { RecoveryDoc, recoveryTask } from "./recovery.ts";
import { signIn } from "./sign-in.ts";

/** The adapter's name and version, which the server keeps in each binding. */
export const ADAPTER = "hamlet-pi 0.1.0";
/** The pinned harness this adapter drives. */
export const HARNESS = "pi-durable 1.11.0";

/** The entries one page of a told conversation holds. */
const PAGE = 200;

/** What the harness's answer to an abort says to the server. */
const HOW_WITHDRAWN = {
    aborted: "withdrawn",
    already_placed: "placed",
    settled: "ended",
    not_found: "unknown",
} as const;

const CAPABILITIES: Capability[] = [
    "operations",
    "attempts",
    "admission",
    "cancel",
    "recovery",
    "updates",
    "history",
];

/** How every conversation runs: tools one at a time, the server's retry waits, and no retry inside a stream. */
const SETTINGS = {
    toolExecution: "sequential",
    retry: { maxRetries: 3, baseDelayMs: 1000, maxAgentDelayMs: 30_000 },
    stream: { maxRetries: 0 },
    compaction: compaction(DEFAULT_WINDOW),
} satisfies HarnessSettings;

/**
 * When pi compacts a conversation of a model with `window` tokens of context on its own: only where an answer
 * would no longer fit, past the server's compaction point, so the server's reflection and a chief's choice to keep
 * the conversation whole come first.
 */
function compaction(
    window: number,
): NonNullable<HarnessSettings["compaction"]> {
    return {
        reserveTokens: Math.round(window * ANSWER_SHARE),
        backgroundTokens: 0,
    };
}

/** The runtime id the server gave this store when it made it. */
const RuntimeDoc = defineDoc<{ id: string }>({
    kind: "hamlet.runtime",
    version: 1,
    scope: "session",
    initial: () => ({ id: "" }),
    checkpointWhen: () => false,
});

/** A conversation the server created, by the key it created it under. */
type Bound = {
    conversation: ConversationId;
    agent: number;
    kind: ConversationKind;
    model: ModelRef;
};

const BindingsDoc = defineDoc<{ byKey: Record<string, Bound> }>({
    kind: "hamlet.bindings",
    version: 1,
    scope: "session",
    initial: () => ({ byKey: {} }),
    checkpointWhen: () => false,
});

/** How a runtime is started: its id, its store, and a faux script in place of real models. */
export type RuntimeOptions = {
    readonly runtime: string;
    readonly store: string;
    /** The server has not seen this runtime's store made yet, so it may be made now. */
    readonly fresh: boolean;
    readonly faux: string | undefined;
};

/** Runs the runtime over `channel` until the server goes, which ends the process. */
export async function run(
    options: RuntimeOptions,
    channel: Channel,
    available: Provider[] = providers(dirname(options.store)),
): Promise<void> {
    const context = BACKGROUND_CONTEXT;
    const exists = existsSync(options.store);
    if (!exists && !options.fresh) {
        const reply = await hello(channel, null, "missing");
        rejectedExit(reply);
        return;
    }
    mkdirSync(dirname(options.store), { recursive: true });
    const models = createModels();
    const registry = createRegistry();
    const harness = await Harness.open(
        await openNodeSqliteStorage(options.store),
        {
            models,
            registry,
            settings: SETTINGS,
            onReport: (error) => {
                process.stderr.write(`pi: ${String(error)}\n`);
            },
        },
        context,
    );
    let recorded = exists
        ? ((await harness.snapshot(RuntimeDoc, context))?.id ?? null)
        : null;
    // The store's file is made before its id is kept, so a first start that was stopped between them leaves a store with
    // no id, which the next one takes.
    if (recorded === null && options.fresh) {
        await harness.commit(async (tx) => {
            (await tx.doc(RuntimeDoc)).id = options.runtime;
        }, context);
        recorded = options.runtime;
    }
    const reply = await hello(channel, recorded, exists ? "opened" : "created");
    if (reply.type !== "welcome") {
        await harness.close(context);
        rejectedExit(reply);
        return;
    }
    const runtime = new Runtime(harness, registry, models, channel, available);
    await runtime.start(reply.tools, options.faux, reply.windows, context);
}

async function hello(
    channel: Channel,
    runtime: string | null,
    store: "created" | "opened" | "missing",
): Promise<ServerReply> {
    return channel.request({
        type: "hello",
        versions: [PROTOCOL_VERSION],
        adapter: ADAPTER,
        harness: HARNESS,
        runtime,
        store,
        capabilities: CAPABILITIES,
    });
}

function rejectedExit(reply: ServerReply): void {
    const words =
        reply.type === "rejected"
            ? reply.words
            : `The server answered the hello with ${reply.type}.`;
    process.stderr.write(`hamlet-pi: ${words}\n`);
    process.exit(1);
}

/** A bound conversation as this process knows it. */
type Known = Bound & { key: string; sessionId: string };

/** What a conversation was last told to be doing. */
type Doing = {
    live?: LiveState | undefined;
    inbox?: InboxState | undefined;
    /** The tokens its context holds, as last measured. */
    context?: number;
    /** Whether its context is being measured, and whether again after that. */
    measuring?: "once" | "again" | undefined;
    told?: string;
};

/** The open harness serving the server's requests. */
class Runtime {
    readonly #harness: Harness;
    readonly #registry: Registry;
    readonly #models: MutableModels;
    readonly #channel: Channel;
    /** By the conversation's id as the protocol spells it. */
    readonly #known = new Map<string, Known>();
    /** The `kept` of conversations whose earlier entries are being told, held until they are. */
    readonly #replaying = new Map<string, Outgoing[]>();
    /** The submissions the server requested to take back, whose end is told by the answer. */
    readonly #withdrawing = new Set<string>();
    readonly #bySession = new Map<string, Known>();
    /** What each conversation does, as last told to the server. */
    readonly #doing = new Map<string, Doing>();
    /** The generation task of each conversation's model call in flight, which a stopped call ends. */
    readonly #generations = new Map<string, TaskId>();
    /** Each conversation's requests, handled in their order. */
    readonly #lines = new Map<string, Promise<void>>();
    /** The input each conversation is admitting, until the server is told its submission. */
    readonly #admitting = new Map<string, Promise<void>>();
    readonly #waits = new Waits();
    readonly #gate: Gate;
    readonly #recovery: ReturnType<typeof recoveryTask>;
    readonly #signins = new Map<string, ReturnType<typeof signIn>>();
    readonly #credentialJobs = new Set<Promise<unknown>>();
    /** Set once the server asked the runtime to close, so the Session's end lets the close handler exit. */
    #closing = false;
    readonly #providers: Provider[];
    #providerFaux: Provider | undefined;

    constructor(
        harness: Harness,
        registry: Registry,
        models: MutableModels,
        channel: Channel,
        available: Provider[],
    ) {
        this.#harness = harness;
        this.#registry = registry;
        this.#models = models;
        this.#channel = channel;
        this.#providers = available;
        this.#recovery = recoveryTask(harness, channel);
        // C37: one script calls the conversation's tools, and only its output comes back to the model.
        // Nested calls go through the same tools, so the server decides each as it does any other call.
        this.#registry.install(
            createCodemodeExtension({
                sandbox: new CodemodeSandbox(),
                models: false,
            }),
        );
        // What a turn learns of a provider's limits goes to the server as it is learnt.
        onSeen((provider, limits) =>
            channel.send({ type: "limits", provider, limits }),
        );
        this.#gate = {
            credentials: (scope, provider) =>
                serverCredentials(
                    channel,
                    scope,
                    provider,
                    this.#credentialJobs,
                ),
            finished: async (scope) => {
                await channel.request({
                    type: "credential_request",
                    scope,
                    action: "end",
                });
            },
            // By model: conversations of other windows run beside this one.
            selected: (model) => {
                SETTINGS.compaction = {
                    ...SETTINGS.compaction,
                    modelOverrides: {
                        ...SETTINGS.compaction.modelOverrides,
                        [`${model.provider}/${model.id}`]: compaction(
                            model.contextWindow,
                        ),
                    },
                };
            },
            attempt: async (sessionId, model) => {
                const known =
                    sessionId === undefined
                        ? undefined
                        : this.#bySession.get(sessionId);
                if (known === undefined)
                    return {
                        ok: false,
                        words: "This model call belongs to no conversation the server bound.",
                    };
                const key = randomUUID();
                const input = await this.#input(known.conversation);
                const answer = await channel.request({
                    type: "attempt",
                    conversation: String(known.conversation),
                    key,
                    model,
                    ...(input === undefined ? {} : { submission: input }),
                });
                switch (answer.type) {
                    case "allowance":
                        return {
                            ok: true,
                            key,
                            selection: answer.selection,
                            ...(answer.credential?.type !== "api_key" ||
                            answer.credential.key === undefined
                                ? {}
                                : { apiKey: answer.credential.key }),
                        };
                    case "stopped": {
                        const live = await harness.snapshot(
                            LiveDoc,
                            known.conversation,
                            BACKGROUND_CONTEXT,
                        );
                        // Without a run the call is a compaction asked for by
                        // itself: no turn to end, and its signal never aborts.
                        if (live?.run === undefined)
                            return { ok: false, words: answer.words };
                        if (live.compactions?.some((item) => item.blocking)) {
                            await harness.commit(async (tx) => {
                                (
                                    await tx.doc(
                                        RecoveryDoc,
                                        known.conversation,
                                    )
                                ).stopped = true;
                            }, BACKGROUND_CONTEXT);
                            return { ok: false, words: answer.words };
                        }
                        return {
                            ok: false,
                            words: answer.words,
                            ...(answer.notice === undefined
                                ? {}
                                : {
                                      stop: (signal) =>
                                          this.#stopCall(
                                              known,
                                              answer.notice as Mark,
                                              signal,
                                          ),
                                  }),
                        };
                    }
                    default:
                        return { ok: false, words: unexpected(answer) };
                }
            },
            charge: async (key, usage: Usage) => {
                const answer = await channel.request({
                    type: "usage",
                    key,
                    usage,
                });
                if (answer.type !== "charged")
                    throw new Error(unexpected(answer));
            },
            scrub: async <T>(value: T): Promise<T> => {
                const answer = await channel.request({ type: "scrub", value });
                if (answer.type !== "scrubbed")
                    throw new Error("The server could not scrub model output.");
                return answer.value as T;
            },
        };
    }

    async start(
        tools: readonly ToolSpec[],
        faux: string | undefined,
        windows: Record<string, number>,
        context: Context,
    ): Promise<void> {
        if (faux !== undefined) {
            const script = await readScript(faux);
            this.#providerFaux = scriptedProvider(
                script,
                () => "",
                (streams) => streams,
            );
            this.#models.setProvider(
                scriptedProvider(
                    script,
                    (options) => {
                        const known =
                            options?.sessionId === undefined
                                ? undefined
                                : this.#bySession.get(options.sessionId);
                        if (known === undefined) return "";
                        return queueOf(script, known.agent, known.kind);
                    },
                    (streams) => allowedStreams(streams, this.#gate),
                ),
            );
        }
        const bindings = await this.#harness.snapshot(BindingsDoc, context);
        for (const [key, bound] of Object.entries(bindings?.byKey ?? {})) {
            const known = await this.#remember(key, bound, context);
            this.#window(known, windows[key]);
            this.#measure(String(known.conversation));
        }
        this.#registry.install(this.#extension(tools));
        this.#harness.observeCommits({
            advance: ({ changes }) => {
                const requests = new Map<number, string>();
                for (const change of changes)
                    if (
                        change.type === "submission" &&
                        change.value.requestId !== undefined &&
                        change.value.entry !== undefined
                    )
                        requests.set(
                            change.value.entry,
                            change.value.requestId,
                        );
                const changed = new Set<string>();
                // Told after what the conversation does, so the server reads a settled input against its live state.
                const settled: Outgoing[] = [];
                for (const change of changes) {
                    if (change.type === "entry") {
                        const conversation = String(
                            change.value.conversationId,
                        );
                        if (!this.#known.has(conversation)) continue;
                        const kept: Outgoing = {
                            type: "kept",
                            conversation,
                            item: itemOf(
                                change.value,
                                requests.get(change.value.id),
                            ),
                        };
                        const held = this.#replaying.get(conversation);
                        if (held === undefined) this.#channel.send(kept);
                        else held.push(kept);
                        this.#measure(conversation);
                    } else if (change.type === "submission") {
                        const { value } = change;
                        const conversation = String(value.conversationId);
                        if (
                            !this.#known.has(conversation) ||
                            value.requestId === undefined ||
                            // The answer to the withdrawal tells how it ended.
                            this.#withdrawing.has(String(value.id)) ||
                            (value.status !== "done" &&
                                value.status !== "unanswered")
                        )
                            continue;
                        settled.push({
                            type: "settled",
                            conversation,
                            request: value.requestId,
                            status: value.status,
                            ...(value.status === "unanswered"
                                ? {
                                      reason: value.reason,
                                      ...(value.detail === undefined
                                          ? {}
                                          : { detail: value.detail }),
                                  }
                                : {}),
                        });
                    } else if (
                        change.type === "document" &&
                        (change.kind === "change" ||
                            change.kind === "retire") &&
                        (change.record.kind === LiveDoc.definition.kind ||
                            change.record.kind === InboxDoc.definition.kind) &&
                        change.conversationId !== undefined
                    ) {
                        const conversation = String(change.conversationId);
                        if (!this.#known.has(conversation)) continue;
                        const doing = this.#doing.get(conversation) ?? {};
                        const value =
                            change.kind === "change" ? change.value : undefined;
                        if (change.record.kind === LiveDoc.definition.kind)
                            doing.live = value as LiveState | undefined;
                        else doing.inbox = value as InboxState | undefined;
                        this.#doing.set(conversation, doing);
                        changed.add(conversation);
                    }
                }
                for (const conversation of changed) this.#tell(conversation);
                for (const message of settled) this.#channel.send(message);
            },
            // The runtime ends with its Session: a closed Session runs no conversation. A close the server asked for
            // is the close handler's to finish (its credential drain ends it), so the exit is only for an unexpected end.
            end: () => {
                if (!this.#closing) process.exit(0);
            },
        });
        this.#channel.serve(
            (request) => this.#serve(request),
            // No agent runs without its server (S21); what was cut off carries on in the next runtime.
            () => process.exit(0),
        );
        this.#harness.resume();
    }

    /** Tells the server what `conversation` does, when that changed. */
    #tell(conversation: string): void {
        const doing = this.#doing.get(conversation);
        if (doing === undefined) return;
        const message = doing.live?.generation?.message as
            | AssistantMessage
            | undefined;
        const partial: Partial | undefined =
            message === undefined
                ? undefined
                : { at: message.timestamp, blocks: blocksOf(message) };
        const live = {
            type: "live" as const,
            conversation,
            running: doing.live?.run !== undefined,
            pending:
                doing.inbox?.items.filter((item) => item.mode !== "write")
                    .length ?? 0,
            ...(partial === undefined ? {} : { partial }),
            ...((doing.live?.compactions?.length ?? 0) > 0
                ? { compacting: true }
                : {}),
            ...(doing.context === undefined ? {} : { context: doing.context }),
        };
        const told = JSON.stringify(live);
        if (doing.told === told) return;
        doing.told = told;
        this.#channel.send(live);
    }

    /** Measures the tokens `conversation`'s context holds and tells the server. */
    #measure(conversation: string): void {
        const doing = this.#doing.get(conversation) ?? {};
        this.#doing.set(conversation, doing);
        if (doing.measuring !== undefined) {
            doing.measuring = "again";
            return;
        }
        doing.measuring = "once";
        void (async () => {
            while (doing.measuring !== undefined) {
                doing.measuring = "once";
                const known = this.#known.get(conversation);
                const handle =
                    known === undefined
                        ? undefined
                        : await this.#harness.conversation(
                              known.conversation,
                              BACKGROUND_CONTEXT,
                          );
                if (handle !== undefined)
                    doing.context = contextTokens(
                        await handle.context(BACKGROUND_CONTEXT),
                    );
                if (doing.measuring === "once") doing.measuring = undefined;
            }
        })()
            .catch(() => {
                doing.measuring = undefined;
            })
            .finally(() => this.#tell(conversation));
    }

    /**
     * The runtime's submission id of the input whose turn `conversation` runs now, once the server was told of it. The
     * turn may begin before then, and the server cannot tell whose turn an unknown submission is.
     */
    async #input(conversation: ConversationId): Promise<string | undefined> {
        const live = await this.#harness.snapshot(
            LiveDoc,
            conversation,
            BACKGROUND_CONTEXT,
        );
        const input = live?.run?.inputs[0];
        if (input === undefined) return undefined;
        await this.#admitting.get(String(conversation));
        return String(input);
    }

    /**
     * Ends the turn of a model call the server stopped: keeps `notice`, ends the call's generation as stopped, and
     * resolves once the call's signal says so.
     */
    async #stopCall(
        known: Known,
        notice: Mark,
        signal: AbortSignal | undefined,
    ): Promise<void> {
        const conversation = String(known.conversation);
        await this.#harness.commit(async (tx) => {
            await tx.appendEntry(known.conversation, {
                kind: notice.kind,
                data: notice.data as never,
            });
        }, BACKGROUND_CONTEXT);
        const task = this.#generations.get(conversation);
        if (task !== undefined)
            void this.#harness
                .abortTask(task, BACKGROUND_CONTEXT)
                .catch(() => {});
        if (signal === undefined || signal.aborted) return;
        await new Promise<void>((resolve) =>
            signal.addEventListener("abort", () => resolve(), { once: true }),
        );
    }

    async #remember(
        key: string,
        bound: Bound,
        context: Context,
    ): Promise<Known> {
        const provider = await this.#harness.snapshot(
            ProviderDoc,
            bound.conversation,
            context,
        );
        if (provider === undefined)
            throw new Error(
                `Conversation ${bound.conversation} has no provider session`,
            );
        const known = { ...bound, key, sessionId: provider.sessionId };
        this.#known.set(String(bound.conversation), known);
        this.#bySession.set(provider.sessionId, known);
        // Each conversation looks its own model up, so the endpoint keeps listing every one.
        const { provider: endpoint, id } = bound.model;
        if (
            endpoint !== FAUX.provider &&
            this.#models.getModel(endpoint, id) === undefined
        )
            this.#models.setProvider(
                modelProvider(
                    bound.model,
                    this.#gate,
                    this.#providers,
                    this.#models.getProvider(endpoint)?.getModels(),
                ),
            );
        return known;
    }

    #window(known: Known, window: number | undefined): void {
        if (window === undefined) return;
        const model = this.#models.getModel(
            known.model.provider,
            known.model.id,
        );
        if (model === undefined) return;
        model.contextWindow = window;
        this.#gate.selected?.(model);
    }

    #extension(tools: readonly ToolSpec[]) {
        return hamletExtension(
            {
                channel: this.#channel,
                harness: this.#harness,
                recovery: this.#recovery,
                waits: this.#waits,
                input: (conversation) => this.#input(conversation),
                knows: (conversation) => this.#known.has(conversation),
                generating: (conversation, task) =>
                    this.#generations.set(conversation, task),
            },
            tools,
        );
    }

    /** Processes `request` after the earlier requests of its conversation. */
    #serve(request: ServerRequest): void {
        if (request.type === "provider_control") {
            this.#signins.get(request.scope)?.control(request);
            return;
        }
        if (request.type === "provider_request")
            this.#signins.set(request.id, signIn(this.#channel, request.id));
        const line =
            request.type === "provider_request"
                ? request.id
                : request.type === "create" || request.type === "fork"
                  ? `create:${request.key}`
                  : "conversation" in request
                    ? request.conversation
                    : "";
        const previous = this.#lines.get(line) ?? Promise.resolve();
        const next = previous.then(async () => {
            const answered = this.#answer(request).catch((error: unknown) => {
                this.#channel.send({
                    type: "error",
                    re: request.id,
                    code: "failed",
                    message:
                        error instanceof Error ? error.message : String(error),
                });
            });
            if (request.type !== "submit") return answered;
            this.#admitting.set(line, answered);
            await answered;
            this.#admitting.delete(line);
        });
        this.#lines.set(line, next);
        void next.finally(() => {
            if (this.#lines.get(line) === next) this.#lines.delete(line);
        });
    }

    async #answer(request: ServerRequest): Promise<void> {
        const context = BACKGROUND_CONTEXT;
        const re = request.id;
        switch (request.type) {
            case "tools":
                this.#registry.install(this.#extension(request.tools));
                return;
            case "provider_request": {
                const session = this.#signins.get(re);
                if (session === undefined)
                    throw new Error("Missing provider session");
                try {
                    const result = await providerWork(
                        request,
                        {
                            interaction: session.interaction,
                            providers: this.#providers,
                            credentials: serverCredentials(
                                this.#channel,
                                re,
                                request.provider,
                                this.#credentialJobs,
                            ),
                        },
                        this.#providerFaux,
                    );
                    this.#channel.send({
                        type: "provider_result",
                        re,
                        ...result,
                    });
                } finally {
                    session.stop();
                    this.#signins.delete(re);
                }
                return;
            }
            case "provider_control":
                return;
            case "create": {
                const known = await this.#create(request, context);
                const conversation = String(known.conversation);
                const earlier = entriesOf(request.earlier ?? []).length;
                // What it keeps meanwhile follows what it began with.
                if (earlier > 0) this.#replaying.set(conversation, []);
                this.#channel.send({ type: "created", re, conversation });
                if (earlier === 0) return;
                try {
                    await this.#tellKept(known, earlier, context);
                } finally {
                    const held = this.#replaying.get(conversation) ?? [];
                    this.#replaying.delete(conversation);
                    for (const message of held) this.#channel.send(message);
                }
                return;
            }
            case "fork": {
                const known = await this.#fork(request, re, context);
                if (known === undefined) return;
                this.#channel.send({
                    type: "created",
                    re,
                    conversation: String(known.conversation),
                });
                return;
            }
            case "submit":
            case "write": {
                const conversation = await this.#conversation(
                    request.conversation,
                    re,
                    context,
                );
                if (conversation === undefined) return;
                const known = this.#known.get(request.conversation);
                if (request.type === "submit" && known !== undefined)
                    this.#window(known, request.window);
                await fault("before_admit");
                const submission = await conversation.submit(
                    request.type === "submit"
                        ? {
                              type: "input",
                              content:
                                  request.images === undefined ||
                                  request.images.length === 0
                                      ? request.content
                                      : [
                                            {
                                                type: "text" as const,
                                                text: request.content,
                                            },
                                            ...request.images.map(
                                                ({ data, mime }) => ({
                                                    type: "image" as const,
                                                    data,
                                                    mimeType: mime,
                                                }),
                                            ),
                                        ],
                              requestId: request.request,
                              whenBusy: request.steer ? "steer" : "followUp",
                              ...(request.mark === undefined
                                  ? {}
                                  : {
                                        entry: {
                                            kind: request.mark.kind,
                                            data: request.mark.data as never,
                                        },
                                    }),
                          }
                        : {
                              type: "write",
                              requestId: request.request,
                              entry: {
                                  kind: request.mark.kind,
                                  data: request.mark.data as never,
                                  // A write that changes the context runs a boundary, which places queued inputs.
                                  ...(request.boundary === true
                                      ? { edits: [] }
                                      : {}),
                                  ...(request.content === undefined
                                      ? {}
                                      : {
                                            model: [
                                                {
                                                    role: "user" as const,
                                                    content: [
                                                        {
                                                            type: "text" as const,
                                                            text: request.content,
                                                        },
                                                    ],
                                                    timestamp: Date.now(),
                                                },
                                            ],
                                        }),
                              },
                          },
                    context,
                );
                const record = await submission.status(context);
                await fault("after_admit");
                this.#channel.send({
                    type: "admitted",
                    re,
                    submission: String(submission.id),
                    status: record.status,
                    ...(record.status === "unanswered"
                        ? {
                              reason: record.reason,
                              ...(record.detail === undefined
                                  ? {}
                                  : { detail: record.detail }),
                          }
                        : {}),
                });
                return;
            }
            case "compact": {
                const conversation = await this.#conversation(
                    request.conversation,
                    re,
                    context,
                );
                if (conversation === undefined) return;
                const task = await conversation.compact(
                    request.instructions,
                    context,
                );
                this.#channel.send({
                    type: "admitted",
                    re,
                    submission: String(task),
                    status: "done",
                });
                return;
            }
            case "configure": {
                const known = this.#known.get(request.conversation);
                if (known === undefined) {
                    this.#channel.send({
                        type: "error",
                        re,
                        code: "unknown_conversation",
                        message: `No conversation ${request.conversation} in this runtime.`,
                    });
                    return;
                }
                const { tools } = request;
                const registered = this.#registry
                    .snapshot()
                    .tools()
                    .map(({ tool }) => tool);
                // C37: the server names code mode like any tool, and its scripts reach only the tools the
                // conversation has.
                const named = (names: readonly string[]) =>
                    registered.filter((tool) => names.includes(tool.name));
                await this.#harness.commit(
                    (tx) =>
                        configure(tx, known.conversation, {
                            tools:
                                "only" in tools
                                    ? named(tools.only)
                                    : { remove: named(tools.remove) },
                        }),
                    context,
                );
                this.#channel.send({ type: "configured", re });
                return;
            }
            case "cancel": {
                const conversation = await this.#conversation(
                    request.conversation,
                    re,
                    context,
                );
                if (conversation === undefined) return;
                await conversation.abort(context);
                // The crash fixture can withhold the acknowledgement while later requests still arrive.
                void fault("before_cancelled").then(() =>
                    this.#channel.send({ type: "cancelled", re }),
                );
                return;
            }
            case "withdraw": {
                const known = this.#known.get(request.conversation);
                if (known === undefined) {
                    this.#channel.send({
                        type: "error",
                        re,
                        code: "unknown_conversation",
                        message: `No conversation ${request.conversation} in this runtime.`,
                    });
                    return;
                }
                // Its end is not told as a settled input: the server learns it from the answer.
                this.#withdrawing.add(request.submission);
                try {
                    const result = await this.#harness.abortSubmission(
                        Number(request.submission) as SubmissionId,
                        context,
                        known.conversation,
                    );
                    this.#channel.send({
                        type: "withdrawn",
                        re,
                        how: HOW_WITHDRAWN[result],
                    });
                } finally {
                    this.#withdrawing.delete(request.submission);
                }
                return;
            }
            case "history": {
                const conversation = await this.#conversation(
                    request.conversation,
                    re,
                    context,
                );
                if (conversation === undefined) return;
                const before =
                    request.before === undefined
                        ? undefined
                        : Number(request.before);
                if (before !== undefined && !Number.isSafeInteger(before)) {
                    this.#channel.send({
                        type: "error",
                        re,
                        code: "malformed",
                        message: `${request.before} is not an entry of this runtime.`,
                    });
                    return;
                }
                // By entry ids, which every runtime of this store reads alike.
                const page = await conversation.entries(
                    {
                        order: "descending",
                        ...(before === undefined
                            ? {}
                            : { maxEntryId: (before - 1) as EntryId }),
                    },
                    request.limit,
                    undefined,
                    context,
                );
                const items = page.items.map((entry) => itemOf(entry));
                this.#channel.send({
                    type: "page",
                    re,
                    items: items.reverse(),
                    earlier: page.next !== undefined,
                });
                return;
            }
            case "close": {
                // Running work is signalled and waited on; what it did not finish carries on in the next runtime.
                this.#closing = true;
                for (const session of this.#signins.values()) session.stop();
                await this.#harness.close(context).catch(() => {});
                while (this.#credentialJobs.size)
                    await Promise.allSettled([...this.#credentialJobs]);
                process.exit(0);
                return;
            }
            case "status": {
                const conversations = [];
                for (const [conversation, known] of this.#known) {
                    const live = await this.#harness.snapshot(
                        LiveDoc,
                        known.conversation,
                        context,
                    );
                    conversations.push({
                        conversation,
                        running: live?.run !== undefined,
                    });
                }
                this.#channel.send({ type: "statuses", re, conversations });
                return;
            }
            case "answered": {
                this.#waits.answered(request.key);
                return;
            }
            default: {
                const unhandled: never = request;
                throw new Error(`Unhandled request ${String(unhandled)}`);
            }
        }
    }

    async #create(
        request: Extract<ServerRequest, { type: "create" }>,
        context: Context,
    ): Promise<Known> {
        const { key } = request;
        const already = [...this.#known.values()].find(
            (known) => known.key === key,
        );
        if (already !== undefined) return already;
        if (
            request.model.provider === FAUX.provider &&
            this.#models.getProvider(FAUX.provider) === undefined
        )
            throw new Error("This runtime was started without a faux script.");
        const bound = await this.#harness.commit(async (tx) => {
            const bindings = await tx.doc(BindingsDoc);
            const kept = bindings.byKey[key];
            if (kept !== undefined) return { ...kept };
            const record = await tx.createConversation({
                ownership: { kind: "ownerless" },
            });
            await configure(tx, record.id, {
                model: {
                    provider: request.model.provider,
                    modelId: request.model.id,
                },
            });
            // Made now, so each model call can be distinguished by its session from the first.
            await tx.doc(ProviderDoc, record.id);
            for (const entry of entriesOf(request.earlier ?? []))
                await tx.appendEntry(record.id, entry);
            const made: Bound = {
                conversation: record.id,
                agent: request.agent,
                kind: request.kind,
                model: request.model,
            };
            bindings.byKey[key] = made;
            return made;
        }, context);
        return this.#remember(key, bound, context);
    }

    /**
     * Tells the server the first `count` entries `known` keeps, those it was made with, oldest first; it keeps each
     * once.
     */
    async #tellKept(
        known: Known,
        count: number,
        context: Context,
    ): Promise<void> {
        const conversation = await this.#harness.conversation(
            known.conversation,
            context,
        );
        if (conversation === undefined) return;
        let left = count;
        let cursor: Cursor | undefined;
        do {
            const page = await conversation.entries(
                { order: "ascending" },
                Math.min(PAGE, left),
                cursor,
                context,
            );
            for (const entry of page.items.slice(0, left))
                this.#channel.send({
                    type: "kept",
                    conversation: String(known.conversation),
                    item: itemOf(entry),
                });
            left -= page.items.length;
            cursor = page.next;
        } while (cursor !== undefined && left > 0);
    }

    /** A copy of a bound conversation up to one of its entries, made once per key; it has a provider session of its own. */
    async #fork(
        request: Extract<ServerRequest, { type: "fork" }>,
        re: string,
        context: Context,
    ): Promise<Known | undefined> {
        const { key } = request;
        const already = [...this.#known.values()].find(
            (known) => known.key === key,
        );
        if (already !== undefined) return already;
        const parent = this.#known.get(request.conversation);
        const at = Number(request.at);
        if (parent === undefined || !Number.isSafeInteger(at)) {
            this.#channel.send({
                type: "error",
                re,
                code: "unknown_conversation",
                message: `No entry ${request.at} of a conversation ${request.conversation} in this runtime.`,
            });
            return undefined;
        }
        const bound = await this.#harness.commit(async (tx) => {
            const bindings = await tx.doc(BindingsDoc);
            const kept = bindings.byKey[key];
            if (kept !== undefined) return { ...kept };
            const record = await tx.forkConversation(
                parent.conversation,
                at as EntryId,
                { ownership: { kind: "ownerless" } },
            );
            await configure(tx, record.id, {
                model: {
                    provider: parent.model.provider,
                    modelId: parent.model.id,
                },
            });
            await tx.doc(ProviderDoc, record.id);
            const made: Bound = {
                conversation: record.id,
                agent: parent.agent,
                kind: parent.kind,
                model: parent.model,
            };
            bindings.byKey[key] = made;
            return made;
        }, context);
        return this.#remember(key, bound, context);
    }

    async #conversation(
        id: string,
        re: string,
        context: Context,
    ): Promise<Conversation | undefined> {
        const known = this.#known.get(id);
        const conversation =
            known === undefined
                ? undefined
                : await this.#harness.conversation(known.conversation, context);
        if (conversation === undefined)
            this.#channel.send({
                type: "error",
                re,
                code: "unknown_conversation",
                message: `No conversation ${id} in this runtime.`,
            });
        return conversation;
    }
}
