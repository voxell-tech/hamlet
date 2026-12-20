// One call of the provider `claude`: Claude's tool calls end the call and park its query until pi brings their
// results in the next call, and a finished answer parks it until the conversation's next input; any other call starts
// a query. That query resumes the Claude Code session the last one ended with while pi's history is still that
// session's, else one written from pi's history.
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import {
    type EffortLevel,
    type Options,
    type Query,
    query,
    type SDKAssistantMessage,
    type SDKMessage,
    type SDKPartialAssistantMessage,
    type SDKUserMessage,
} from "@anthropic-ai/claude-agent-sdk";
import type {
    Api,
    AssistantMessage,
    AssistantMessageEventStream,
    JsonObject,
    Message,
    Model,
    SimpleStreamOptions,
    Tool,
    ToolResultMessage,
    TranscriptContext,
} from "@earendil-works/pi-ai";
import { calculateCost } from "@earendil-works/pi-ai/models";
import {
    getCurrentSystemPrompt,
    getCurrentTools,
} from "@earendil-works/pi-ai/utils/transcript";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import {
    CallToolRequestSchema,
    type CallToolResult,
    ListToolsRequestSchema,
} from "@modelcontextprotocol/sdk/types.js";
import {
    deleteSession,
    getSessionPath,
    normalizeProjectPath,
} from "cc-session-io";
import { emptyAnswer, environment, type Folders, PROVIDER } from "./claude.ts";
import {
    appendResults,
    importSession,
    TOOL_PREFIX,
    userContent,
} from "./claude-history.ts";
import {
    type Checkpoint,
    checkpointPath,
    saveCheckpoint,
    takeCheckpoint,
} from "./claude-sessions.ts";
import {
    type ClaudeUsage,
    claudeEvent,
    claudeUsage,
    seen,
    unknown,
} from "./limits.ts";
import type { Limits } from "./protocol.ts";

/** How long a query waits at its tool calls before it is stopped; their results then start a new one. */
const IDLE_MS = 5 * 60_000;

/** How long a query waits after its answer for the conversation's next input before it is stopped. */
const TURN_IDLE_MS = 2 * 60_000;

/** The prompt of a query whose history ends at tool results its own query no longer waits for. */
const CONTINUE =
    "[Your session was interrupted and resumed. What precedes this ends with the tool result you were waiting for. Continue the task from there.]";

/** The words a turn fails with when Claude bills past the plan, which a subscription login is for. */
const OVERAGE =
    "Claude is billing this beyond your plan, to extra usage, so Hamlet stopped. It goes on once your plan's limit resets.";

/** pi's thinking levels as Claude's efforts, where a model's own map names none. */
const EFFORTS: Record<string, EffortLevel> = {
    minimal: "low",
    low: "low",
    medium: "medium",
    high: "high",
    xhigh: "max",
    max: "max",
};

/** The Claude program and its folders. */
export type Program = { readonly at: Folders; readonly program: string };

/** A query stopped at Claude's tool calls or after its answer, by the pi session it answers. */
type Parked = {
    readonly run: Run;
    /** Where pi keeps the answer the query stopped at. */
    readonly at: number;
    /** The tool calls the query waits for; none after a finished answer. */
    readonly calls: readonly string[];
    readonly answer: string;
    readonly timer: NodeJS.Timeout;
};

const parked = new Map<string, Parked>();

/** Answers one call of `model` into `out`. */
export function answer(
    claude: Program,
    model: Model<Api>,
    context: TranscriptContext,
    options: SimpleStreamOptions | undefined,
    out: AssistantMessageEventStream,
): void {
    const messages = context.messages.filter((m) => m.role !== "system");
    const reply = new Reply(model, out, messages.length, options?.signal);
    if (options?.signal?.aborted === true) {
        reply.fail("The call was stopped.", true);
        return;
    }
    // A summary pi requests runs apart, leaving the conversation's query be.
    const session =
        options?.cacheRetention === "none" || options?.sessionId === undefined
            ? undefined
            : checkpointPath(claude.at, options.sessionId);
    const messageDigests = session === undefined ? [] : messages.map(digest);
    const append = getCurrentSystemPrompt(context.messages);
    const tools = getCurrentTools(context.messages);
    const instructions = digest(JSON.stringify([append, tools], orderedKeys));
    const start = () => {
        if (options?.signal?.aborted === true) {
            reply.fail("The call was stopped.", true);
            return;
        }
        try {
            new Run(claude, model, messages, options, reply, session, {
                append,
                tools,
                instructions,
                messageDigests,
            });
        } catch {
            reply.fail("Claude's session could not be opened.");
        }
    };
    const held = session === undefined ? undefined : parked.get(session);
    if (session !== undefined && held !== undefined) {
        parked.delete(session);
        clearTimeout(held.timer);
        if (held.run.refusal !== undefined) {
            reply.fail(held.run.refusal);
            return;
        }
        const after = messages.slice(held.at + 1);
        const continues =
            !held.run.closed &&
            messageDigests[held.at] === held.answer &&
            held.run.accepts(
                model.id,
                instructions,
                options?.reasoning,
                messageDigests,
            );
        if (
            continues &&
            held.calls.length === 0 &&
            after.length > 0 &&
            after.every((m) => m.role === "user")
        ) {
            reply.sessionDecision = "continued-turn";
            held.run.next(reply, messageDigests, after);
            return;
        }
        const results = toolResults(after, held.calls);
        if (continues && held.calls.length > 0 && results !== undefined) {
            reply.sessionDecision = "continued-query";
            held.run.resume(reply, messageDigests, results);
            return;
        }
        held.run.close();
        void held.run.finished.then(start);
        return;
    }
    start();
}

/** All and only the results of the named calls. */
function toolResults(
    messages: readonly Message[],
    calls: readonly string[],
): ToolResultMessage[] | undefined {
    const results = messages.filter((m) => m.role === "toolResult");
    const ids = new Set(results.map((result) => result.toolCallId));
    return results.length === messages.length &&
        results.length === calls.length &&
        ids.size === calls.length &&
        calls.every((id) => ids.has(id))
        ? results
        : undefined;
}

/** One query of the Claude program, which may answer several calls of pi. */
class Run {
    readonly finished: Promise<void>;
    readonly #claude: Program;
    readonly #session: string | undefined;
    readonly #input = new Input();
    readonly #query: Query;
    /** MCP calls waiting for their results, and results that came before their call. */
    readonly #waiting = new Map<string, (result: CallToolResult) => void>();
    readonly #early = new Map<string, CallToolResult>();
    /** Messages already streamed as events, whose whole copies are passed over. */
    readonly #streamed = new Set<string>();
    /** The Claude sessions this query wrote or superseded, removed at its next kept answer or once it ends. */
    readonly #sessions = new Set<string>();
    readonly #model: string;
    readonly #instructions: string;
    readonly #reasoning: SimpleStreamOptions["reasoning"];
    /** Digests of pi's messages as of the call answered last. */
    #messageDigests: readonly string[];
    /** The Claude Code session the query writes. */
    #id: string | undefined;
    #reply: Reply | undefined;
    #closed = false;
    #refusal: string | undefined;

    constructor(
        claude: Program,
        model: Model<Api>,
        messages: readonly Message[],
        options: SimpleStreamOptions | undefined,
        reply: Reply,
        session: string | undefined,
        {
            append,
            tools,
            instructions,
            messageDigests,
        }: {
            append: string;
            tools: readonly Tool[];
            instructions: string;
            messageDigests: readonly string[];
        },
    ) {
        this.#claude = claude;
        this.#session = session;
        this.#messageDigests = messageDigests;
        this.#model = model.id;
        this.#instructions = instructions;
        this.#reasoning = options?.reasoning;
        const turn = messages.findLastIndex((m) => m.role !== "user") + 1;
        const prompt = messages.slice(turn);
        const history =
            prompt.length === 0 ? messages : messages.slice(0, turn);
        const before =
            session === undefined ? undefined : takeCheckpoint(session);
        const [reused, reason] = this.#restore(before, history);
        const resume =
            reused ??
            (history.length === 0
                ? undefined
                : importSession(history, claude.at, model.id));
        if (resume !== undefined) this.#sessions.add(resume);
        reply.sessionDecision = reason;
        this.#input.push(prompt.length === 0 ? CONTINUE : inputOf(prompt));
        this.#query = query({
            prompt: this.#input,
            options: {
                pathToClaudeCodeExecutable: claude.program,
                cwd: claude.at.work,
                env: environment(claude.at),
                // Claude Code's own tools, settings, MCP servers and slash commands are off; pi's tools run in pi.
                tools: [],
                settingSources: [],
                strictMcpConfig: true,
                verbatimPrompts: true,
                includePartialMessages: true,
                systemPrompt: {
                    type: "preset",
                    preset: "claude_code",
                    ...(append === "" ? {} : { append }),
                },
                mcpServers: {
                    hamlet: this.#server(tools),
                },
                canUseTool: async (name, input) =>
                    name.startsWith(TOOL_PREFIX)
                        ? { behavior: "allow", updatedInput: input }
                        : {
                              behavior: "deny",
                              message: `${name} is not one of this conversation's tools.`,
                          },
                model: model.id,
                ...thinking(model, options?.reasoning),
                ...(resume === undefined ? {} : { resume }),
                stderr: (data) => process.stderr.write(`claude: ${data}`),
            },
        });
        this.#attach(reply);
        this.finished = this.#consume();
    }

    get closed(): boolean {
        return this.#closed;
    }

    /** Why the query was stopped for good, when it was. */
    get refusal(): string | undefined {
        return this.#refusal;
    }

    /** Answers `reply` once `results` reach the calls they answer. */
    resume(
        reply: Reply,
        messageDigests: readonly string[],
        results: readonly ToolResultMessage[],
    ): void {
        this.#claim();
        this.#messageDigests = messageDigests;
        this.#attach(reply);
        for (const result of results) {
            const answer: CallToolResult = {
                content: result.content.map((block) =>
                    block.type === "text"
                        ? { type: "text", text: block.text }
                        : {
                              type: "image",
                              data: block.data,
                              mimeType: block.mimeType,
                          },
                ),
                isError: result.isError,
            };
            const waiting = this.#waiting.get(result.toolCallId);
            this.#waiting.delete(result.toolCallId);
            if (waiting === undefined)
                this.#early.set(result.toolCallId, answer);
            else waiting(answer);
        }
    }

    /** Answers `reply` with Claude's answer to `prompt`, the conversation's next input. */
    next(
        reply: Reply,
        messageDigests: readonly string[],
        prompt: readonly Message[],
    ): void {
        this.#claim();
        this.#messageDigests = messageDigests;
        this.#attach(reply);
        this.#input.push(inputOf(prompt));
    }

    /** Stops the Claude program, failing the call it answers. */
    close(): void {
        if (this.#closed) return;
        this.#closed = true;
        this.#input.end();
        this.#query.close();
        for (const waiting of this.#waiting.values())
            waiting({
                content: [{ type: "text", text: "The query ended." }],
                isError: true,
            });
        this.#waiting.clear();
        this.#reply?.fail(
            this.#refusal ?? "The Claude program stopped before it answered.",
        );
        this.#reply = undefined;
    }

    /** Whether a call of `model` under `instructions` at `reasoning`, with the history `messageDigests`, continues this query. */
    accepts(
        model: string,
        instructions: string,
        reasoning: SimpleStreamOptions["reasoning"],
        messageDigests: readonly string[],
    ): boolean {
        return (
            this.#model === model &&
            this.#instructions === instructions &&
            // The query's thinking is set when it starts.
            this.#reasoning === reasoning &&
            this.#messageDigests.every(
                (hash, index) => hash === messageDigests[index],
            )
        );
    }

    #restore(
        before: Checkpoint | undefined,
        history: readonly Message[],
    ): [string | undefined, string] {
        if (before === undefined)
            return [undefined, history.length === 0 ? "new" : "no-checkpoint"];
        this.#sessions.add(before.id);
        if (before.model !== this.#model) return [undefined, "model-changed"];
        if (before.instructions !== this.#instructions)
            return [undefined, "instructions-or-tools-changed"];
        if (
            history.length < before.history.length ||
            (before.calls === undefined &&
                history.length !== before.history.length) ||
            this.#messageDigests
                .slice(0, before.history.length)
                .some((hash, index) => hash !== before.history[index])
        )
            return [undefined, "history-changed"];
        const { at } = this.#claude;
        if (
            !existsSync(
                getSessionPath(
                    before.id,
                    normalizeProjectPath(at.work),
                    at.config,
                ),
            )
        )
            return [undefined, "missing-transcript"];
        if (before.calls === undefined) return [before.id, "resumed"];
        const results = toolResults(
            history.slice(before.history.length),
            before.calls,
        );
        return results !== undefined &&
            appendResults(at, before.id, before.calls, results)
            ? [before.id, "resumed-tool-wait"]
            : [undefined, "interrupted-tool-wait"];
    }

    /** Removes the checkpoint before the running process can add another message. */
    #claim(): void {
        if (this.#session !== undefined) takeCheckpoint(this.#session);
        if (this.#id !== undefined) this.#sessions.add(this.#id);
    }

    #keep(answer: string, calls?: string[]): void {
        const session = this.#session;
        const id = this.#id;
        if (session === undefined || id === undefined) return;
        if (
            saveCheckpoint(session, {
                id,
                model: this.#model,
                instructions: this.#instructions,
                history: [...this.#messageDigests, answer],
                ...(calls === undefined ? {} : { calls }),
            })
        ) {
            this.#sessions.delete(id);
            // The query outlives its answer, so the transcripts it superseded go now.
            this.#remove();
        }
    }

    /** Removes the Claude Code transcripts in `#sessions`. */
    #remove(): void {
        const { at } = this.#claude;
        for (const id of this.#sessions) {
            try {
                deleteSession(id, at.work, at.config);
            } catch {
                process.stderr.write(
                    "claude session: transcript cleanup failed\n",
                );
            }
        }
        this.#sessions.clear();
    }

    #attach(reply: Reply): void {
        this.#reply = reply;
        reply.onAbort(() => this.close());
    }

    /** The MCP server `hamlet`, offering `tools` with their schemas as pi has them. */
    #server(tools: readonly Tool[]) {
        const server = new McpServer(
            { name: "hamlet", version: "0.1.0" },
            { capabilities: { tools: {} } },
        );
        server.server.setRequestHandler(ListToolsRequestSchema, async () => ({
            tools: tools.map((tool) => ({
                name: tool.name,
                description: tool.description,
                inputSchema: { type: "object" as const, ...tool.parameters },
            })),
        }));
        server.server.setRequestHandler(CallToolRequestSchema, (request) => {
            // Claude Code names the tool_use each call is for, which pairs it with pi's result.
            const id = request.params._meta?.["claudecode/toolUseId"];
            if (typeof id !== "string")
                throw new Error(`${request.params.name} came with no call id.`);
            const early = this.#early.get(id);
            this.#early.delete(id);
            return early === undefined
                ? new Promise<CallToolResult>((resolve) =>
                      this.#waiting.set(id, resolve),
                  )
                : early;
        });
        return { type: "sdk" as const, name: "hamlet", instance: server };
    }

    async #consume(): Promise<void> {
        try {
            for await (const message of this.#query) this.#take(message);
        } catch (error) {
            this.#reply?.fail(
                error instanceof Error ? error.message : String(error),
            );
            this.#reply = undefined;
        } finally {
            this.close();
            this.#remove();
        }
    }

    #take(message: SDKMessage): void {
        const reply = this.#reply;
        switch (message.type) {
            case "system":
                if (message.subtype === "init") {
                    this.#id = message.session_id;
                    this.#sessions.add(message.session_id);
                }
                return;
            case "rate_limit_event":
                seen(PROVIDER, claudeEvent(message.rate_limit_info));
                if (message.rate_limit_info.isUsingOverage === true) {
                    this.#refusal = OVERAGE;
                    this.#claim();
                    this.close();
                }
                return;
            case "stream_event": {
                const { event } = message;
                if (event.type === "message_start")
                    this.#streamed.add(event.message.id);
                reply?.event(event);
                if (event.type === "message_stop") this.#park();
                return;
            }
            case "assistant":
                // Claude Code's notices of its own failures, which the result reports.
                if (message.message.model === "<synthetic>") return;
                if (this.#streamed.has(message.message.id)) return;
                reply?.whole(message.message);
                this.#park();
                return;
            case "result":
                if (message.subtype !== "success")
                    reply?.fail(
                        message.errors.join("\n") ||
                            `Claude stopped: ${message.subtype}`,
                    );
                else if (message.is_error)
                    reply?.fail(message.result || "Claude reported an error.");
                else if (reply !== undefined) {
                    const answer = digest(reply.message);
                    this.#keep(answer);
                    reply.finish();
                    this.#reply = undefined;
                    this.#wait(reply.at, [], answer, TURN_IDLE_MS);
                    return;
                }
                this.#reply = undefined;
                this.close();
                return;
            default:
                return;
        }
    }

    /** Ends the call at Claude's tool calls, if it made any, and keeps the query for pi's results. */
    #park(): void {
        const reply = this.#reply;
        if (reply === undefined || reply.calls.length === 0) return;
        this.#reply = undefined;
        const answer = digest(reply.message);
        this.#keep(answer, reply.calls);
        reply.finish("toolUse");
        this.#wait(reply.at, reply.calls, answer, IDLE_MS);
    }

    /** Keeps the query for pi's next call of its session, stopping it after `idle` milliseconds without one. */
    #wait(
        at: number,
        calls: readonly string[],
        answer: string,
        idle: number,
    ): void {
        const session = this.#session;
        if (session === undefined) {
            this.close();
            return;
        }
        parked.set(session, {
            run: this,
            at,
            calls,
            answer,
            timer: setTimeout(() => {
                this.close();
                void this.finished.then(() => {
                    if (parked.get(session)?.run === this)
                        parked.delete(session);
                });
            }, idle).unref(),
        });
    }
}

type StreamEvent = SDKPartialAssistantMessage["event"];
type Block = SDKAssistantMessage["message"]["content"][number];
type Delta = Extract<StreamEvent, { type: "content_block_delta" }>["delta"];
type Content = SDKUserMessage["message"]["content"];

/** Claude's token counts, as message events and whole messages carry them. */
type Tokens = {
    input_tokens?: number | null;
    output_tokens?: number | null;
    cache_read_input_tokens?: number | null;
    cache_creation_input_tokens?: number | null;
};

/** The answer to one call of pi, written as Claude's message events come. */
class Reply {
    /** How many messages the call was given, which is where pi keeps this answer. */
    readonly at: number;
    sessionDecision?: string;
    readonly #model: Model<Api>;
    readonly #out: AssistantMessageEventStream;
    readonly #signal: AbortSignal | undefined;
    readonly #message: AssistantMessage;
    /** The open blocks of the message being streamed, by Claude's index: where each is, and a call's input so far. */
    readonly #open = new Map<number, { at: number; json: string }>();
    #started = false;
    #ended = false;
    #stop: AssistantMessage["stopReason"] = "stop";
    #aborted: (() => void) | undefined;

    constructor(
        model: Model<Api>,
        out: AssistantMessageEventStream,
        at: number,
        signal: AbortSignal | undefined,
    ) {
        this.at = at;
        this.#model = model;
        this.#out = out;
        this.#signal = signal;
        this.#message = emptyAnswer(model);
    }

    get message(): AssistantMessage {
        return this.#message;
    }

    get calls(): string[] {
        return this.#message.content.flatMap((b) =>
            b.type === "toolCall" ? [b.id] : [],
        );
    }

    /** Calls `stop` once if pi stops this call while it runs. */
    onAbort(stop: () => void): void {
        this.#aborted = () => {
            this.fail("The call was stopped.", true);
            stop();
        };
        if (this.#signal?.aborted === true) this.#aborted();
        else
            this.#signal?.addEventListener("abort", this.#aborted, {
                once: true,
            });
    }

    /** Processes one event of the streamed message. */
    event(event: StreamEvent): void {
        switch (event.type) {
            case "message_start":
                // Blocks left open by a stream Claude Code gave up on are never finished.
                for (const { at } of [...this.#open.values()].sort(
                    (a, b) => b.at - a.at,
                ))
                    this.#message.content.splice(at, 1);
                this.#open.clear();
                this.#tokens(event.message.usage);
                return;
            case "content_block_start":
                this.#begin(event.index, event.content_block);
                return;
            case "content_block_delta":
                this.#delta(event.index, event.delta);
                return;
            case "content_block_stop":
                this.#end(event.index);
                return;
            case "message_delta": {
                const reason = event.delta.stop_reason;
                this.#stop =
                    reason === "tool_use"
                        ? "toolUse"
                        : reason === "max_tokens"
                          ? "length"
                          : "stop";
                this.#tokens(event.usage);
                return;
            }
            default:
                return;
        }
    }

    /** Processes a message Claude Code delivered whole, without streaming it. */
    whole(message: SDKAssistantMessage["message"]): void {
        for (const block of message.content) {
            const index = -1 - this.#message.content.length;
            this.#begin(index, block);
            if (block.type === "text")
                this.#delta(index, { type: "text_delta", text: block.text });
            else if (block.type === "thinking") {
                this.#delta(index, {
                    type: "thinking_delta",
                    thinking: block.thinking,
                    estimated_tokens: null,
                });
                this.#delta(index, {
                    type: "signature_delta",
                    signature: block.signature,
                });
            } else if (block.type === "tool_use")
                this.#delta(index, {
                    type: "input_json_delta",
                    partial_json: JSON.stringify(block.input ?? {}),
                });
            this.#end(index);
        }
        this.#tokens(message.usage);
    }

    finish(stop?: "toolUse"): void {
        if (this.#ended) return;
        this.#start();
        const reason = stop ?? (this.#stop === "length" ? "length" : "stop");
        this.#message.stopReason = reason;
        this.#report();
        this.#close();
        this.#out.push({ type: "done", reason, message: this.#message });
        this.#out.end(this.#message);
    }

    fail(words: string, aborted = false): void {
        if (this.#ended) return;
        const reason = aborted ? "aborted" : "error";
        this.#message.stopReason = reason;
        this.#message.errorMessage = words;
        this.#report();
        this.#close();
        this.#out.push({ type: "error", reason, error: this.#message });
        this.#out.end(this.#message);
    }

    #report(): void {
        if (this.sessionDecision === undefined) return;
        const { cacheRead, cacheWrite } = this.#message.usage;
        const { stopReason } = this.#message;
        process.stderr.write(
            `${new Date().toISOString()} claude session: ${this.sessionDecision} model=${this.#model.id} cacheRead=${cacheRead} cacheWrite=${cacheWrite} stop=${stopReason}\n`,
        );
    }

    #close(): void {
        this.#ended = true;
        if (this.#aborted !== undefined)
            this.#signal?.removeEventListener("abort", this.#aborted);
    }

    #start(): void {
        if (this.#started) return;
        this.#started = true;
        this.#out.push({ type: "start", partial: this.#message });
    }

    #begin(index: number, block: Block): void {
        if (this.#ended) return;
        const content = this.#message.content;
        if (block.type === "text") content.push({ type: "text", text: "" });
        else if (block.type === "thinking")
            content.push({
                type: "thinking",
                thinking: "",
                thinkingSignature: "",
            });
        else if (
            block.type === "tool_use" &&
            block.name.startsWith(TOOL_PREFIX)
        )
            content.push({
                type: "toolCall",
                id: block.id,
                name: block.name.slice(TOOL_PREFIX.length),
                arguments: {},
            });
        // Claude Code refuses a call of any other tool itself, and Claude tries again.
        else return;
        this.#start();
        const at = content.length - 1;
        this.#open.set(index, { at, json: "" });
        const type = KINDS[content[at]?.type ?? "text"];
        this.#out.push({
            type: `${type}_start`,
            contentIndex: at,
            partial: this.#message,
        });
    }

    #delta(index: number, delta: Delta): void {
        const open = this.#open.get(index);
        const block = open && this.#message.content[open.at];
        if (open === undefined || block === undefined) return;
        const partial = this.#message;
        const contentIndex = open.at;
        if (block.type === "text" && delta.type === "text_delta") {
            block.text += delta.text;
            this.#out.push({
                type: "text_delta",
                contentIndex,
                delta: delta.text,
                partial,
            });
        } else if (
            block.type === "thinking" &&
            delta.type === "signature_delta"
        )
            block.thinkingSignature =
                (block.thinkingSignature ?? "") + delta.signature;
        else if (block.type === "thinking" && delta.type === "thinking_delta") {
            block.thinking += delta.thinking;
            this.#out.push({
                type: "thinking_delta",
                contentIndex,
                delta: delta.thinking,
                partial,
            });
        } else if (
            block.type === "toolCall" &&
            delta.type === "input_json_delta"
        ) {
            open.json += delta.partial_json;
            this.#out.push({
                type: "toolcall_delta",
                contentIndex,
                delta: delta.partial_json,
                partial,
            });
        }
    }

    #end(index: number): void {
        const open = this.#open.get(index);
        const block = open && this.#message.content[open.at];
        if (open === undefined || block === undefined) return;
        this.#open.delete(index);
        const partial = this.#message;
        const contentIndex = open.at;
        if (block.type === "text")
            this.#out.push({
                type: "text_end",
                contentIndex,
                content: block.text,
                partial,
            });
        else if (block.type === "thinking")
            this.#out.push({
                type: "thinking_end",
                contentIndex,
                content: block.thinking,
                partial,
            });
        else {
            block.arguments = parsed(open.json);
            this.#out.push({
                type: "toolcall_end",
                contentIndex,
                toolCall: block,
                partial,
            });
        }
    }

    #tokens(tokens: Tokens | undefined): void {
        if (tokens === undefined) return;
        const usage = this.#message.usage;
        usage.input = tokens.input_tokens ?? usage.input;
        usage.output = tokens.output_tokens ?? usage.output;
        usage.cacheRead = tokens.cache_read_input_tokens ?? usage.cacheRead;
        usage.cacheWrite =
            tokens.cache_creation_input_tokens ?? usage.cacheWrite;
        usage.totalTokens =
            usage.input + usage.output + usage.cacheRead + usage.cacheWrite;
        usage.cost = calculateCost(this.#model, usage);
    }
}

/** pi's user messages as one input of Claude's. */
function inputOf(prompt: readonly Message[]): Exclude<Content, string> {
    // pi's images name their own media type, which Anthropic checks.
    return prompt.flatMap((m) => {
        if (m.role !== "user") return [];
        const content = userContent(m);
        return typeof content === "string"
            ? [{ type: "text" as const, text: content }]
            : content;
    }) as Exclude<Content, string>;
}

/** A digest of `value`: a system prompt, or what a message of pi's says, leaving out when and at what cost. */
function digest(value: string | Message): string {
    const said =
        typeof value === "string"
            ? value
            : JSON.stringify(
                  [
                      value.role,
                      value.content,
                      value.role === "toolResult"
                          ? [value.toolCallId, value.isError]
                          : null,
                  ],
                  orderedKeys,
              );
    return createHash("sha256").update(said).digest("hex");
}

/** The server's scrub round trip can reorder the keys of an answer. */
function orderedKeys(_key: string, value: unknown): unknown {
    if (value === null || typeof value !== "object" || Array.isArray(value))
        return value;
    return Object.fromEntries(
        Object.entries(value).sort(([left], [right]) =>
            left < right ? -1 : left > right ? 1 : 0,
        ),
    );
}

/** The events' name of each kind of content. */
const KINDS = {
    text: "text",
    thinking: "thinking",
    toolCall: "toolcall",
} as const;

function parsed(json: string): JsonObject {
    try {
        const value: unknown = JSON.parse(json || "{}");
        return typeof value === "object" &&
            value !== null &&
            !Array.isArray(value)
            ? (value as JsonObject)
            : {};
    } catch {
        return {};
    }
}

/** How hard `model` thinks at pi's `reasoning`: off when pi requests none and the model can stop thinking. */
function thinking(
    model: Model<Api>,
    reasoning: SimpleStreamOptions["reasoning"],
): Partial<Options> {
    const levels: Partial<Record<string, string | null>> =
        model.thinkingLevelMap ?? {};
    if (reasoning === undefined)
        return model.reasoning && levels.off !== null
            ? { thinking: { type: "disabled" } }
            : {};
    const mapped = levels[reasoning];
    const effort =
        mapped === undefined
            ? EFFORTS[reasoning]
            : Object.values(EFFORTS).includes(mapped as EffortLevel)
              ? (mapped as EffortLevel)
              : undefined;
    // Newer models omit their thinking's words unless asked for a summary of them.
    return effort === undefined
        ? {}
        : { effort, extraArgs: { "thinking-display": "summarized" } };
}

/** A query's streaming input: its prompt, open until the query ends. */
class Input implements AsyncIterable<SDKUserMessage> {
    readonly #queue: SDKUserMessage[] = [];
    #wake: (() => void) | undefined;
    #ended = false;

    push(content: Content): void {
        this.#queue.push({
            type: "user",
            message: { role: "user", content },
            parent_tool_use_id: null,
        });
        this.#wake?.();
    }

    end(): void {
        this.#ended = true;
        this.#wake?.();
    }

    async *[Symbol.asyncIterator](): AsyncIterator<SDKUserMessage> {
        for (;;) {
            const next = this.#queue.shift();
            if (next !== undefined) {
                yield next;
                continue;
            }
            if (this.#ended) return;
            await new Promise<void>((resolve) => {
                this.#wake = resolve;
            });
            this.#wake = undefined;
        }
    }
}

/**
 * The Claude plan's limits, asked of the Claude program: the call is the SDK's `/usage`, which the SDK names
 * experimental, so a program that lacks it, or answers with something else, returns none.
 */
export async function limits(
    claude: Program,
    signal: AbortSignal,
): Promise<Limits> {
    const input = new Waiting();
    // The program counts reading its limits as nonessential traffic, so
    // the guard against that traffic would leave them out.
    const { CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: _, ...env } = environment(
        claude.at,
    );
    const asked = query({
        prompt: input,
        options: {
            pathToClaudeCodeExecutable: claude.program,
            cwd: claude.at.work,
            env,
            tools: [],
            settingSources: [],
            strictMcpConfig: true,
            stderr: (data) => process.stderr.write(`claude: ${data}`),
        },
    });
    const stop = () => asked.close();
    signal.addEventListener("abort", stop, { once: true });
    try {
        const read =
            asked.usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET;
        if (typeof read !== "function") return unknown();
        const usage: ClaudeUsage = await read.call(asked, {
            skipBehaviors: true,
        });
        if (signal.aborted) throw new Error("in time");
        return claudeUsage(usage);
    } finally {
        signal.removeEventListener("abort", stop);
        input.end();
        asked.close();
    }
}

/** A prompt that sends nothing until it ends, so the program only answers control requests. */
class Waiting implements AsyncIterable<SDKUserMessage> {
    #end: (() => void) | undefined;
    readonly #ended = new Promise<void>((resolve) => {
        this.#end = resolve;
    });

    end(): void {
        this.#end?.();
    }

    [Symbol.asyncIterator](): AsyncIterator<SDKUserMessage> {
        return {
            next: async () => {
                await this.#ended;
                return { done: true, value: undefined };
            },
        };
    }
}
