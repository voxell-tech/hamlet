// The provider `claude`: Claude models answered by Anthropic's own Claude program through its Agent SDK, on the
// chief's Claude login, which that program keeps in the runtime's folder (ADR 0014).
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
    chmodSync,
    existsSync,
    mkdirSync,
    readFileSync,
    rmSync,
    writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { delimiter, dirname, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import {
    type Api,
    type AssistantMessage,
    createAssistantMessageEventStream,
    type Model,
    type ProviderAuthInteraction,
    type SimpleStreamOptions,
    type TranscriptContext,
} from "@earendil-works/pi-ai";
import { createProvider, type Provider } from "@earendil-works/pi-ai/models";
import { anthropicProvider } from "@earendil-works/pi-ai/providers/anthropic";
import {
    download,
    downloadable,
    downloaded,
    forLibc,
    machine,
    useDownloaded,
} from "./claude-install.ts";
import { withLiveModels } from "./live-models.ts";

export const PROVIDER = "claude";

/** How the Claude program names Hamlet in the requests it makes. */
const APP = "hamlet/0.1.0";

/** How long `claude auth login` has to give its link. */
const LINK_WAIT_MS = 30_000;

/** The Claude program's folders: its own (`CLAUDE_CONFIG_DIR`) and the one it works in. */
export type Folders = { readonly config: string; readonly work: string };

/**
 * pi compacts and runs every tool, so the Claude program compacts
 * nothing, loads no MCP servers or tools of its own and adds no prompts pi did not write.
 */
const GUARDS = {
    DISABLE_AUTO_COMPACT: "1",
    ENABLE_CLAUDEAI_MCP_SERVERS: "0",
    ENABLE_TOOL_SEARCH: "false",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
    CLAUDE_CODE_RESUME_INTERRUPTED_TURN_MAX_AGE_MS: "1",
    CLAUDE_CODE_SILENT_TURN_REMINDER: "0",
    CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH: "16384",
};

/** The packages `claude-query.ts` loads, optional dependencies of pi. */
const PACKAGES = [
    "@anthropic-ai/claude-agent-sdk",
    "@modelcontextprotocol/sdk/server/mcp.js",
    "cc-session-io",
];

/** Where to find the Claude program and its folders, by the provider made with them. */
const programs = new WeakMap<
    Provider,
    () => { at: Folders; program: string } | undefined
>();

/**
 * The Claude program `provider` runs, when it is the provider `claude` and the program is installed with pi or
 * already downloaded. It is never downloaded here.
 */
export function programOf(
    provider: Provider,
): { at: Folders; program: string } | undefined {
    return programs.get(provider)?.();
}

/**
 * The provider, with its folders in `home`; none when this computer has no Claude program. Where pi was installed
 * without the program's packages, as a release is, they are downloaded into `home` when Claude is first signed in to
 * or called.
 */
export function claudeProvider(given: string): Provider | undefined {
    const home = plain(given);
    const local = PACKAGES.every(installed);
    if (local ? executable() === undefined : !downloadable()) return undefined;
    const at = {
        config: join(home, "claude"),
        work: join(home, "claude-work"),
    };
    mkdirSync(at.config, { recursive: true });
    mkdirSync(at.work, { recursive: true });
    const ready = async (
        progress: (message: string) => void,
        signal?: AbortSignal,
    ): Promise<string> => {
        const from = local ? undefined : await download(home, progress, signal);
        if (from !== undefined) useDownloaded(from);
        const program = executable(from);
        if (program === undefined)
            throw new Error("Claude's program is not installed.");
        return program;
    };
    const streamed = (
        model: Model<Api>,
        context: TranscriptContext,
        options?: SimpleStreamOptions,
    ) => {
        const out = createAssistantMessageEventStream();
        // Loaded on first use, so pi runs without the optional Claude packages.
        ready(() => {}, options?.signal)
            .then(async (program) => ({
                program,
                loaded: await import("./claude-query.ts"),
            }))
            .then(
                ({ program, loaded }) =>
                    loaded.answer(
                        { at, program },
                        model,
                        context,
                        options,
                        out,
                    ),
                (error: unknown) => {
                    const failed: AssistantMessage = {
                        ...emptyAnswer(model),
                        stopReason: "error",
                        errorMessage: String(error),
                    };
                    out.push({ type: "error", reason: "error", error: failed });
                    out.end(failed);
                },
            );
        return out;
    };
    const snapshot = anthropicProvider()
        .getModels()
        .filter((m) => !/-20\d{6}$/.test(m.id));
    const made = withLiveModels(
        createProvider({
            id: PROVIDER,
            name: "Claude",
            auth: {
                oauth: {
                    name: "Claude",
                    isSubscription: true,
                    loginLabel: "Sign in to Claude",
                    // The login stays in the Claude program; the server keeps only this marker that it was made.
                    login: async (interaction) => {
                        const program = await ready(
                            (message) =>
                                interaction.notify({
                                    type: "progress",
                                    message,
                                }),
                            interaction.signal,
                        );
                        await signIn(at, program, interaction);
                        return {
                            type: "oauth",
                            access: randomUUID(),
                            refresh: randomUUID(),
                            expires: Number.MAX_SAFE_INTEGER,
                        };
                    },
                    refresh: async (credential) => credential,
                    toAuth: async (credential) => ({
                        apiKey: credential.access,
                    }),
                },
            },
            models: snapshot.map((m) => ({ ...m, provider: PROVIDER })),
            api: { stream: streamed, streamSimple: streamed },
        }),
        // The Claude program knows the models the chief's plan offers, more
        // recent than the snapshot pi was built with.
        async (_root, _key, signal) => {
            const program = await ready(() => {}, signal);
            const loaded = await import("./claude-query.ts");
            const offered = await loaded.offeredModels({ at, program }, signal);
            // A program may list aliases (`opus`, `sonnet`) that resolve to a wire model, or the wire model itself.
            // An alias of a model the snapshot knows keeps the snapshot's name; any other unresolved entry takes
            // the program's display name. A resolved model the snapshot does not know takes its wire ID, so that
            // an alias listed before it (`default` before `opus`) cannot name it after the alias.
            const listed = new Map<string, { id: string; name?: string }>();
            for (const model of offered) {
                const id = model.resolvedModel ?? model.value;
                if (listed.has(id)) continue;
                const known = snapshot.some((m) => m.id === id);
                const resolved = model.resolvedModel !== undefined;
                const name = resolved
                    ? known
                        ? undefined
                        : id
                    : model.displayName || id;
                listed.set(id, { id, ...(name === undefined ? {} : { name }) });
            }
            return [...listed.values()];
        },
    );
    programs.set(made, () => {
        const from = local ? undefined : downloaded(home);
        if (!local && from === undefined) return undefined;
        if (from !== undefined) useDownloaded(from);
        const program = executable(from);
        return program === undefined ? undefined : { at, program };
    });
    return made;
}

/**
 * `path` without the `\\?\` a Windows server's paths start with, which Node's module lookup cannot follow: the program
 * downloaded under it is otherwise never found.
 */
function plain(path: string): string {
    return /^\\\\\?\\[A-Za-z]:\\/.test(path) ? path.slice(4) : path;
}

/** Whether `name` resolves from pi. */
function installed(name: string): boolean {
    try {
        import.meta.resolve(name);
        return true;
    } catch {
        return false;
    }
}

/**
 * The Claude program: `HAMLET_CLAUDE_EXECUTABLE`, else the one the SDK's package ships for this machine, installed
 * with pi or downloaded into `from`.
 */
function executable(from?: string): string | undefined {
    const chosen = process.env.HAMLET_CLAUDE_EXECUTABLE;
    if (chosen !== undefined && chosen !== "") return chosen;
    const require = createRequire(
        from === undefined ? import.meta.url : join(from, "index.js"),
    );
    const file = process.platform === "win32" ? "claude.exe" : "claude";
    // `npm ci` installs both Linux builds, and a downloaded folder has only the one for this machine's C library.
    const { libc } = machine();
    const program = `@anthropic-ai/claude-agent-sdk-${process.platform}-${process.arch}`;
    for (const name of [program, `${program}-musl`])
        try {
            if (forLibc(name, libc)) return require.resolve(`${name}/${file}`);
        } catch {}
    return undefined;
}

/**
 * The Claude program's environment: this process's without the chief's own Anthropic and Claude variables, so the
 * realm's login is the one used, and with the runtime's Claude folder.
 */
export function environment(at: Folders): Record<string, string> {
    const env: Record<string, string> = {};
    for (const [name, value] of Object.entries(process.env))
        if (value !== undefined && !/^(ANTHROPIC_|CLAUDE|HAMLET_)/.test(name))
            env[name] = value;
    return {
        ...env,
        ...GUARDS,
        CLAUDE_CONFIG_DIR: at.config,
        CLAUDE_AGENT_SDK_CLIENT_APP: APP,
        // A script, as a test's fake program is, runs on the Node running pi.
        PATH: [dirname(process.execPath), env.PATH ?? ""].join(delimiter),
    };
}

/** An answer of `model` with nothing in it yet. */
export function emptyAnswer(model: Model<Api>): AssistantMessage {
    return {
        role: "assistant",
        content: [],
        api: model.api,
        provider: model.provider,
        model: model.id,
        usage: {
            input: 0,
            output: 0,
            cacheRead: 0,
            cacheWrite: 0,
            totalTokens: 0,
            cost: {
                input: 0,
                output: 0,
                cacheRead: 0,
                cacheWrite: 0,
                total: 0,
            },
        },
        stopReason: "stop",
        timestamp: Date.now(),
    };
}

/**
 * Runs `claude auth login` with `BROWSER` set to a script that writes the sign-in link to a file, relays that link,
 * and waits until the Claude program has the login. The code and the token stay with it.
 */
async function signIn(
    at: Folders,
    program: string,
    interaction: ProviderAuthInteraction,
): Promise<void> {
    const link = join(at.work, "sign-in-link");
    rmSync(link, { force: true });
    const script = /\.(mjs|cjs|js)$/.test(program);
    const args = ["auth", "login", "--claudeai"];
    const child = spawn(
        script ? process.execPath : program,
        script ? [program, ...args] : args,
        {
            cwd: at.work,
            env: { ...environment(at), BROWSER: opener(at, link) },
            stdio: ["ignore", "pipe", "pipe"],
            windowsHide: true,
        },
    );
    let said = "";
    child.stdout.on("data", (chunk) => {
        said += String(chunk);
    });
    child.stderr.on("data", (chunk) => {
        said += String(chunk);
    });
    const exited = new Promise<number | null>((resolve) => {
        child.once("close", resolve);
        // Unheard, the error of a program that cannot start ends the runtime.
        child.once("error", (error) => {
            said += String(error);
            resolve(null);
        });
    });
    const { signal } = interaction;
    const stop = () => child.kill();
    signal.addEventListener("abort", stop, { once: true });
    try {
        const url = await Promise.race([
            linkIn(link, signal),
            exited.then(() => undefined),
        ]);
        if (url === undefined)
            throw new Error(
                signal.aborted
                    ? "Sign-in cancelled."
                    : `Claude's sign-in gave no link. ${lastLine(said)}`,
            );
        interaction.notify({
            type: "auth_url",
            url,
            instructions:
                "Sign in to Claude in a browser on the computer Hamlet's server runs on. The sign-in finishes in Claude's own program; Hamlet never sees your login.",
        });
        const code = await exited;
        if (signal.aborted) throw new Error("Sign-in cancelled.");
        if (code !== 0)
            throw new Error(`Claude's sign-in failed. ${lastLine(said)}`);
    } finally {
        signal.removeEventListener("abort", stop);
        child.kill();
        rmSync(link, { force: true });
    }
}

/** Runs `claude auth logout`, so the Claude program forgets the login it keeps. */
export async function signOut(
    { at, program }: { at: Folders; program: string },
    signal: AbortSignal,
): Promise<void> {
    const script = /\.(mjs|cjs|js)$/.test(program);
    const args = ["auth", "logout"];
    const child = spawn(
        script ? process.execPath : program,
        script ? [program, ...args] : args,
        {
            cwd: at.work,
            env: environment(at),
            stdio: ["ignore", "pipe", "pipe"],
            windowsHide: true,
        },
    );
    let said = "";
    child.stdout.on("data", (chunk) => {
        said += String(chunk);
    });
    child.stderr.on("data", (chunk) => {
        said += String(chunk);
    });
    const stop = () => child.kill();
    signal.addEventListener("abort", stop, { once: true });
    try {
        const code = await new Promise<number | null>((resolve, reject) => {
            child.once("close", resolve);
            // A program that cannot start never closes.
            child.once("error", (error) =>
                reject(
                    new Error(`Claude's sign-out could not start. ${error}`),
                ),
            );
        });
        if (signal.aborted) throw new Error("Claude's sign-out took too long.");
        if (code !== 0)
            throw new Error(`Claude's sign-out failed. ${lastLine(said)}`);
    } finally {
        signal.removeEventListener("abort", stop);
    }
}

/** The program `BROWSER` names: it writes the link it is given to `link`. */
function opener(at: Folders, link: string): string {
    if (process.platform === "win32") {
        const script = join(at.work, "sign-in-link.mjs");
        writeFileSync(
            script,
            `import { writeFileSync } from "node:fs";\nwriteFileSync(${JSON.stringify(link)}, process.argv[2] ?? "");\n`,
        );
        const opener = join(at.work, "sign-in-link.cmd");
        writeFileSync(opener, `@"${process.execPath}" "${script}" %*\r\n`);
        return opener;
    }
    const opener = join(at.work, "sign-in-link.sh");
    writeFileSync(
        opener,
        `#!/bin/sh\nprintf '%s' "$1" > '${link.replaceAll("'", "'\\''")}'\n`,
    );
    chmodSync(opener, 0o700);
    return opener;
}

/** The link written to `link`, once it is there. */
async function linkIn(
    link: string,
    signal: AbortSignal,
): Promise<string | undefined> {
    const until = Date.now() + LINK_WAIT_MS;
    while (Date.now() < until && !signal.aborted) {
        if (existsSync(link)) {
            const url = readFileSync(link, "utf8").trim();
            if (url.startsWith("https://")) return url;
        }
        await sleep(100);
    }
    return undefined;
}

function lastLine(text: string): string {
    return (
        text
            .split("\n")
            .map((line) => line.trim())
            .filter((line) => line !== "")
            .at(-1) ?? ""
    );
}
